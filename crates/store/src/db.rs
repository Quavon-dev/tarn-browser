// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::HashSet;
#[cfg(unix)]
use std::fs::{self, Permissions};
use std::fs::{DirBuilder, OpenOptions};
#[cfg(unix)]
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};
use std::path::Path;

use rusqlite::{Connection, OptionalExtension, Row, params};
use shield::ShieldLevel;

use crate::models::{
    AiCommand, Bookmark, Chat, ChatTitle, ChatTurn, Counter, Download, Easel, EaselItem, EaselItemKind, Folder, Group, HistoryEntry, Id, InstalledBackdrop,
    InstalledEffect, InstalledExtension, InstalledTheme, Layout, Note, Profile, SavedWindow, Schedule, ShieldDay, ShieldStats, SiteScript, Slot, Snapshot,
    Snippet, Space, SpaceRule, Tab, TabKind, WebEngine,
};

/// `tabs.opened_by_link` of a localhost link from another app; versions before it read a link.
const OPENED_BY_APP: i64 = 2;

/// The `+` keeps SQLite from finding each title by walking the visits newest first, which takes
/// seconds in a long history, instead of by its address.
const HISTORY: &str = "SELECT url, (SELECT title FROM history WHERE profile_id = ?1 AND url = seen.url ORDER BY +visited_at DESC, id DESC LIMIT 1), v, n, t
     FROM (
         SELECT url, MAX(visited_at) AS v, COUNT(*) AS n, SUM(typed) AS t FROM (
             SELECT url, visited_at, typed FROM history WHERE profile_id = ?1
             ORDER BY visited_at DESC LIMIT ?3
         ) GROUP BY url ORDER BY v DESC LIMIT ?2
     ) AS seen ORDER BY v DESC";

const MIGRATIONS: &[&str] = &[
    include_str!("schema.sql"),
    "CREATE TABLE settings (key TEXT PRIMARY KEY, value TEXT NOT NULL);",
    "ALTER TABLE profiles ADD COLUMN is_dev INTEGER NOT NULL DEFAULT 0;",
    "ALTER TABLE profiles ADD COLUMN color TEXT NOT NULL DEFAULT '';
     CREATE TABLE groups (
         id INTEGER PRIMARY KEY,
         space_id INTEGER NOT NULL REFERENCES spaces(id) ON DELETE CASCADE,
         name TEXT NOT NULL,
         position INTEGER NOT NULL,
         collapsed INTEGER NOT NULL DEFAULT 0
     );
     ALTER TABLE tabs ADD COLUMN group_id INTEGER REFERENCES groups(id) ON DELETE CASCADE;
     CREATE TABLE bookmarks (
         id INTEGER PRIMARY KEY,
         profile_id INTEGER NOT NULL REFERENCES profiles(id) ON DELETE CASCADE,
         parent_id INTEGER REFERENCES bookmarks(id) ON DELETE CASCADE,
         url TEXT,
         title TEXT NOT NULL DEFAULT '',
         position INTEGER NOT NULL,
         created_at INTEGER NOT NULL
     );
     CREATE INDEX bookmarks_profile_parent ON bookmarks(profile_id, parent_id, position);",
    "ALTER TABLE groups ADD COLUMN color TEXT NOT NULL DEFAULT '';",
    "CREATE TABLE site_zoom (
         profile_id INTEGER NOT NULL REFERENCES profiles(id) ON DELETE CASCADE,
         host TEXT NOT NULL,
         zoom REAL NOT NULL,
         PRIMARY KEY (profile_id, host)
     );",
    "ALTER TABLE spaces ADD COLUMN color TEXT NOT NULL DEFAULT '';",
    "CREATE TABLE muted_sites (
         profile_id INTEGER NOT NULL REFERENCES profiles(id) ON DELETE CASCADE,
         host TEXT NOT NULL,
         PRIMARY KEY (profile_id, host)
     );",
    "ALTER TABLE tabs ADD COLUMN pinned_url TEXT;
     ALTER TABLE tabs ADD COLUMN custom_title TEXT NOT NULL DEFAULT '';
     UPDATE tabs SET pinned_url = url WHERE kind != 'ephemeral';",
    "CREATE INDEX tabs_space ON tabs(space_id, kind, folder_id, position);
     CREATE INDEX tabs_folder ON tabs(folder_id);
     CREATE INDEX tabs_group ON tabs(group_id);
     CREATE INDEX folders_space ON folders(space_id);
     CREATE INDEX folders_parent ON folders(parent_id);
     CREATE INDEX groups_space ON groups(space_id);
     CREATE INDEX spaces_profile ON spaces(profile_id);
     CREATE INDEX bookmarks_parent ON bookmarks(parent_id);
     CREATE INDEX downloads_profile ON downloads(profile_id);",
    "UPDATE OR IGNORE site_overrides SET host = rtrim(host, '.') WHERE host LIKE '%.';
     DELETE FROM site_overrides WHERE host LIKE '%.';",
    "CREATE TABLE paused_sites (
         profile_id INTEGER NOT NULL REFERENCES profiles(id) ON DELETE CASCADE,
         host TEXT NOT NULL,
         PRIMARY KEY (profile_id, host)
     );",
    "ALTER TABLE tabs ADD COLUMN web_engine TEXT CHECK (web_engine IN ('webkit', 'chromium'));",
    "CREATE TABLE windows (
         id INTEGER PRIMARY KEY,
         web_engine TEXT CHECK (web_engine IN ('webkit', 'chromium')),
         x REAL NOT NULL,
         y REAL NOT NULL,
         width REAL NOT NULL,
         height REAL NOT NULL,
         space_id INTEGER REFERENCES spaces(id) ON DELETE SET NULL,
         active_tab_id INTEGER REFERENCES tabs(id) ON DELETE SET NULL,
         position INTEGER NOT NULL
     );",
    "ALTER TABLE extensions ADD COLUMN install_id TEXT NOT NULL DEFAULT '';
     ALTER TABLE extensions ADD COLUMN source TEXT NOT NULL DEFAULT '';
     ALTER TABLE extensions ADD COLUMN path TEXT NOT NULL DEFAULT '';
     ALTER TABLE extensions ADD COLUMN archive_sha256 TEXT NOT NULL DEFAULT '';
     ALTER TABLE extensions ADD COLUMN permissions TEXT NOT NULL DEFAULT '';
     ALTER TABLE extensions ADD COLUMN all_sites INTEGER NOT NULL DEFAULT 0;
     ALTER TABLE extensions ADD COLUMN owner_id INTEGER NOT NULL DEFAULT 0;
     DELETE FROM extensions;
     CREATE UNIQUE INDEX extensions_install ON extensions(profile_id, install_id);
     CREATE TABLE extension_permissions (
         profile_id INTEGER NOT NULL REFERENCES profiles(id) ON DELETE CASCADE,
         install_id TEXT NOT NULL,
         host TEXT NOT NULL,
         decision TEXT NOT NULL CHECK (decision IN ('allow', 'deny')),
         PRIMARY KEY (profile_id, install_id, host)
     );
     WITH RECURSIVE split(profile_id, rest, path) AS (
         SELECT CAST(substr(key, 12) AS INTEGER), value || char(10), NULL FROM settings WHERE key LIKE 'extensions.%'
         UNION ALL
         SELECT profile_id, substr(rest, instr(rest, char(10)) + 1), substr(rest, 1, instr(rest, char(10)) - 1) FROM split WHERE rest != ''
     )
     INSERT OR IGNORE INTO extensions (profile_id, name, version, sha256, enabled, install_id, source, path, all_sites)
         SELECT DISTINCT profile_id, '', '', '', 1, lower(hex(randomblob(16))), 'appex', path, 1 FROM split
         WHERE path != '' AND profile_id IN (SELECT id FROM profiles);
     INSERT OR REPLACE INTO settings (key, value) SELECT 'extension_all_sites_notice', '1' WHERE EXISTS (SELECT 1 FROM extensions);
     DELETE FROM settings WHERE key LIKE 'extensions.%';",
    "ALTER TABLE extensions ADD COLUMN asset TEXT NOT NULL DEFAULT '';
     ALTER TABLE extensions ADD COLUMN release_tag TEXT NOT NULL DEFAULT '';",
    "ALTER TABLE profiles ADD COLUMN created_at INTEGER NOT NULL DEFAULT 0;
     UPDATE profiles SET created_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER);
     CREATE TABLE shield_stats (
         profile_id INTEGER PRIMARY KEY REFERENCES profiles(id) ON DELETE CASCADE,
         seed INTEGER NOT NULL,
         tracking_params INTEGER NOT NULL DEFAULT 0,
         https_upgrades INTEGER NOT NULL DEFAULT 0,
         local_blocked INTEGER NOT NULL DEFAULT 0
     );",
    "ALTER TABLE favicons ADD COLUMN updated_at INTEGER NOT NULL DEFAULT 0;
     UPDATE favicons SET updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER);",
    "CREATE VIRTUAL TABLE history_text USING fts5(text, tokenize = 'unicode61 remove_diacritics 2');
     INSERT INTO history_text (history_text, rank) VALUES ('secure-delete', 1);
     CREATE INDEX history_profile_url ON history(profile_id, url);
     CREATE TRIGGER history_text_forget AFTER DELETE ON history BEGIN
         DELETE FROM history_text WHERE rowid = old.id;
     END;",
    "CREATE TABLE shield_daily (
         profile_id INTEGER NOT NULL REFERENCES profiles(id) ON DELETE CASCADE,
         day TEXT NOT NULL,
         counter TEXT NOT NULL,
         n INTEGER NOT NULL,
         PRIMARY KEY (profile_id, day, counter)
     );",
    "CREATE TABLE shield_sites (
         profile_id INTEGER NOT NULL REFERENCES profiles(id) ON DELETE CASCADE,
         host TEXT NOT NULL,
         n INTEGER NOT NULL,
         PRIMARY KEY (profile_id, host)
     );",
    "CREATE TABLE site_css (
         profile_id INTEGER NOT NULL REFERENCES profiles(id) ON DELETE CASCADE,
         host TEXT NOT NULL,
         css TEXT NOT NULL,
         PRIMARY KEY (profile_id, host)
     );",
    "CREATE TABLE site_dark (
         profile_id INTEGER NOT NULL REFERENCES profiles(id) ON DELETE CASCADE,
         host TEXT NOT NULL,
         PRIMARY KEY (profile_id, host)
     );",
    "ALTER TABLE spaces ADD COLUMN schedule_days INTEGER NOT NULL DEFAULT 0;
     ALTER TABLE spaces ADD COLUMN schedule_start INTEGER NOT NULL DEFAULT 0;
     ALTER TABLE spaces ADD COLUMN schedule_end INTEGER NOT NULL DEFAULT 0;",
    "CREATE TABLE snapshots (
         id INTEGER PRIMARY KEY,
         profile_id INTEGER NOT NULL REFERENCES profiles(id) ON DELETE CASCADE,
         name TEXT NOT NULL,
         created_at INTEGER NOT NULL,
         data BLOB NOT NULL
     );
     CREATE INDEX snapshots_profile ON snapshots(profile_id);",
    "CREATE TABLE space_rules (
         id INTEGER PRIMARY KEY,
         host_pattern TEXT NOT NULL UNIQUE,
         space_id INTEGER NOT NULL REFERENCES spaces(id) ON DELETE CASCADE
     );",
    "CREATE TABLE zapped_elements (
         profile_id INTEGER NOT NULL REFERENCES profiles(id) ON DELETE CASCADE,
         host TEXT NOT NULL,
         selector TEXT NOT NULL,
         PRIMARY KEY (profile_id, host, selector)
     );",
    "ALTER TABLE shield_stats ADD COLUMN listed_stopped INTEGER NOT NULL DEFAULT 0;
     ALTER TABLE shield_stats ADD COLUMN popups_blocked INTEGER NOT NULL DEFAULT 0;
     ALTER TABLE shield_stats ADD COLUMN chromium_requests INTEGER NOT NULL DEFAULT 0;",
    "ALTER TABLE history ADD COLUMN typed INTEGER NOT NULL DEFAULT 0;",
    "CREATE TABLE themes (
         id INTEGER PRIMARY KEY,
         source TEXT NOT NULL,
         repo_id INTEGER NOT NULL DEFAULT 0,
         owner_id INTEGER NOT NULL DEFAULT 0,
         tag TEXT NOT NULL DEFAULT '',
         name TEXT NOT NULL,
         version TEXT NOT NULL DEFAULT '',
         scheme TEXT NOT NULL DEFAULT 'dark',
         css TEXT NOT NULL,
         sha256 TEXT NOT NULL DEFAULT '',
         page_css INTEGER NOT NULL DEFAULT 0,
         installed_at INTEGER NOT NULL
     );",
    "CREATE TABLE extension_storage (
         profile_id INTEGER NOT NULL REFERENCES profiles(id) ON DELETE CASCADE,
         install_id TEXT NOT NULL,
         key TEXT NOT NULL,
         value TEXT NOT NULL,
         PRIMARY KEY (profile_id, install_id, key)
     );",
    "ALTER TABLE groups ADD COLUMN icon TEXT NOT NULL DEFAULT '';
     ALTER TABLE folders ADD COLUMN icon TEXT NOT NULL DEFAULT '';",
    "ALTER TABLE spaces ADD COLUMN temporary INTEGER NOT NULL DEFAULT 0;",
    "CREATE TABLE ai_commands (
         id INTEGER PRIMARY KEY,
         profile_id INTEGER NOT NULL REFERENCES profiles(id) ON DELETE CASCADE,
         name TEXT NOT NULL,
         template TEXT NOT NULL
     );
     CREATE INDEX ai_commands_profile ON ai_commands(profile_id);",
    "CREATE TABLE feature_hints (
         profile_id INTEGER NOT NULL REFERENCES profiles(id) ON DELETE CASCADE,
         hint TEXT NOT NULL,
         shown INTEGER NOT NULL,
         last_at INTEGER NOT NULL,
         PRIMARY KEY (profile_id, hint)
     );",
    "CREATE TABLE snippets (
         id INTEGER PRIMARY KEY,
         profile_id INTEGER NOT NULL REFERENCES profiles(id) ON DELETE CASCADE,
         name TEXT NOT NULL,
         body TEXT NOT NULL,
         UNIQUE (profile_id, name)
     );",
    "CREATE TABLE notes (
         id INTEGER PRIMARY KEY,
         profile_id INTEGER NOT NULL REFERENCES profiles(id) ON DELETE CASCADE,
         title TEXT NOT NULL,
         body TEXT NOT NULL,
         updated INTEGER NOT NULL
     );",
    "CREATE TABLE chats (
         id INTEGER PRIMARY KEY AUTOINCREMENT,
         profile_id INTEGER NOT NULL REFERENCES profiles(id) ON DELETE CASCADE,
         title TEXT NOT NULL,
         turns TEXT NOT NULL,
         sources TEXT NOT NULL,
         updated INTEGER NOT NULL
     );
     CREATE INDEX chats_profile ON chats(profile_id, updated);",
    "CREATE TABLE cert_exceptions (
         profile_id INTEGER NOT NULL REFERENCES profiles(id) ON DELETE CASCADE,
         host TEXT NOT NULL,
         port INTEGER NOT NULL,
         fingerprint TEXT NOT NULL,
         PRIMARY KEY (profile_id, host, port)
     );",
    "ALTER TABLE spaces ADD COLUMN hidden INTEGER NOT NULL DEFAULT 0;",
    "ALTER TABLE extensions ADD COLUMN tarn_runtime INTEGER NOT NULL DEFAULT 0;",
    "ALTER TABLE tabs ADD COLUMN page_seen INTEGER NOT NULL DEFAULT 0;
     UPDATE tabs SET page_seen = 1;",
    "ALTER TABLE spaces ADD COLUMN theme_id TEXT;",
    "ALTER TABLE spaces ADD COLUMN share_id TEXT NOT NULL DEFAULT '';",
    "ALTER TABLE folders ADD COLUMN live_source TEXT NOT NULL DEFAULT '';
     CREATE TABLE live_items (
         tab_id INTEGER PRIMARY KEY REFERENCES tabs(id) ON DELETE CASCADE,
         folder_id INTEGER NOT NULL REFERENCES folders(id) ON DELETE CASCADE,
         unread INTEGER NOT NULL DEFAULT 1
     );
     CREATE INDEX live_items_folder ON live_items(folder_id);",
    "ALTER TABLE spaces ADD COLUMN sync_id TEXT;
     ALTER TABLE spaces ADD COLUMN updated_at INTEGER NOT NULL DEFAULT 0;
     UPDATE spaces SET sync_id = lower(hex(randomblob(16))), updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER);
     CREATE UNIQUE INDEX spaces_sync ON spaces(sync_id);
     CREATE TRIGGER spaces_sync_insert AFTER INSERT ON spaces WHEN new.sync_id IS NULL OR new.updated_at = 0 BEGIN
         UPDATE spaces SET sync_id = COALESCE(sync_id, lower(hex(randomblob(16)))), updated_at = CASE updated_at WHEN 0 THEN CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) ELSE updated_at END WHERE id = new.id;
     END;
     CREATE TRIGGER spaces_sync_update AFTER UPDATE OF name, icon, color, position ON spaces WHEN new.updated_at = old.updated_at AND (new.name IS NOT old.name OR new.icon IS NOT old.icon OR new.color IS NOT old.color OR new.position IS NOT old.position) BEGIN
         UPDATE spaces SET updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE id = new.id;
     END;
     ALTER TABLE folders ADD COLUMN sync_id TEXT;
     ALTER TABLE folders ADD COLUMN updated_at INTEGER NOT NULL DEFAULT 0;
     UPDATE folders SET sync_id = lower(hex(randomblob(16))), updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER);
     CREATE UNIQUE INDEX folders_sync ON folders(sync_id);
     CREATE TRIGGER folders_sync_insert AFTER INSERT ON folders WHEN new.sync_id IS NULL OR new.updated_at = 0 BEGIN
         UPDATE folders SET sync_id = COALESCE(sync_id, lower(hex(randomblob(16)))), updated_at = CASE updated_at WHEN 0 THEN CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) ELSE updated_at END WHERE id = new.id;
     END;
     CREATE TRIGGER folders_sync_update AFTER UPDATE OF space_id, parent_id, name, position ON folders WHEN new.updated_at = old.updated_at AND (new.space_id IS NOT old.space_id OR new.parent_id IS NOT old.parent_id OR new.name IS NOT old.name OR new.position IS NOT old.position) BEGIN
         UPDATE folders SET updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE id = new.id;
     END;
     ALTER TABLE tabs ADD COLUMN sync_id TEXT;
     ALTER TABLE tabs ADD COLUMN updated_at INTEGER NOT NULL DEFAULT 0;
     UPDATE tabs SET sync_id = lower(hex(randomblob(16))), updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER);
     CREATE UNIQUE INDEX tabs_sync ON tabs(sync_id);
     CREATE TRIGGER tabs_sync_insert AFTER INSERT ON tabs WHEN new.sync_id IS NULL OR new.updated_at = 0 BEGIN
         UPDATE tabs SET sync_id = COALESCE(sync_id, lower(hex(randomblob(16)))), updated_at = CASE updated_at WHEN 0 THEN CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) ELSE updated_at END WHERE id = new.id;
     END;
     CREATE TRIGGER tabs_sync_update AFTER UPDATE OF space_id, folder_id, kind, pinned_url, custom_title, position ON tabs WHEN new.updated_at = old.updated_at AND (new.space_id IS NOT old.space_id OR new.folder_id IS NOT old.folder_id OR new.kind IS NOT old.kind OR new.pinned_url IS NOT old.pinned_url OR new.custom_title IS NOT old.custom_title OR new.position IS NOT old.position) BEGIN
         UPDATE tabs SET updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE id = new.id;
     END;
     ALTER TABLE bookmarks ADD COLUMN sync_id TEXT;
     ALTER TABLE bookmarks ADD COLUMN updated_at INTEGER NOT NULL DEFAULT 0;
     UPDATE bookmarks SET sync_id = lower(hex(randomblob(16))), updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER);
     CREATE UNIQUE INDEX bookmarks_sync ON bookmarks(sync_id);
     CREATE TRIGGER bookmarks_sync_insert AFTER INSERT ON bookmarks WHEN new.sync_id IS NULL OR new.updated_at = 0 BEGIN
         UPDATE bookmarks SET sync_id = COALESCE(sync_id, lower(hex(randomblob(16)))), updated_at = CASE updated_at WHEN 0 THEN CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) ELSE updated_at END WHERE id = new.id;
     END;
     CREATE TRIGGER bookmarks_sync_update AFTER UPDATE OF parent_id, url, title, position ON bookmarks WHEN new.updated_at = old.updated_at AND (new.parent_id IS NOT old.parent_id OR new.url IS NOT old.url OR new.title IS NOT old.title OR new.position IS NOT old.position) BEGIN
         UPDATE bookmarks SET updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE id = new.id;
     END;
     CREATE TABLE sync_tombstones (
         profile_id INTEGER NOT NULL REFERENCES profiles(id) ON DELETE CASCADE,
         kind TEXT NOT NULL,
         key TEXT NOT NULL,
         deleted_at INTEGER NOT NULL,
         PRIMARY KEY (profile_id, kind, key)
     );
     CREATE TRIGGER spaces_sync_delete AFTER DELETE ON spaces WHEN old.temporary = 0 BEGIN
         INSERT OR REPLACE INTO sync_tombstones SELECT id, 'space', old.sync_id, CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) FROM profiles WHERE id = old.profile_id;
     END;
     CREATE TRIGGER folders_sync_delete AFTER DELETE ON folders BEGIN
         INSERT OR REPLACE INTO sync_tombstones SELECT profile_id, 'folder', old.sync_id, CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) FROM spaces WHERE id = old.space_id AND temporary = 0;
     END;
     CREATE TRIGGER tabs_sync_delete AFTER DELETE ON tabs WHEN old.kind != 'ephemeral' BEGIN
         INSERT OR REPLACE INTO sync_tombstones SELECT profile_id, 'tab', old.sync_id, CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) FROM spaces WHERE id = old.space_id AND temporary = 0;
     END;
     CREATE TRIGGER tabs_sync_unpin AFTER UPDATE OF kind ON tabs WHEN old.kind != 'ephemeral' AND new.kind = 'ephemeral' BEGIN
         INSERT OR REPLACE INTO sync_tombstones SELECT profile_id, 'tab', old.sync_id, CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) FROM spaces WHERE id = old.space_id AND temporary = 0;
     END;
     CREATE TRIGGER bookmarks_sync_delete AFTER DELETE ON bookmarks BEGIN
         INSERT OR REPLACE INTO sync_tombstones SELECT id, 'bookmark', old.sync_id, CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) FROM profiles WHERE id = old.profile_id;
     END;
     ALTER TABLE profiles ADD COLUMN shield_updated_at INTEGER NOT NULL DEFAULT 0;
     CREATE TRIGGER profiles_sync_shield AFTER UPDATE OF shield_level ON profiles WHEN new.shield_updated_at = old.shield_updated_at AND new.shield_level IS NOT old.shield_level BEGIN
         UPDATE profiles SET shield_updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE id = new.id;
     END;
     ALTER TABLE site_overrides ADD COLUMN updated_at INTEGER NOT NULL DEFAULT 0;
     UPDATE site_overrides SET updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER);
     CREATE TRIGGER site_overrides_sync_insert AFTER INSERT ON site_overrides WHEN new.updated_at = 0 BEGIN
         UPDATE site_overrides SET updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE profile_id = new.profile_id AND host = new.host;
     END;
     CREATE TRIGGER site_overrides_sync_update AFTER UPDATE OF shield_level ON site_overrides WHEN new.updated_at = old.updated_at AND new.shield_level IS NOT old.shield_level BEGIN
         UPDATE site_overrides SET updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE profile_id = new.profile_id AND host = new.host;
     END;
     CREATE TRIGGER site_overrides_sync_delete AFTER DELETE ON site_overrides BEGIN
         INSERT OR REPLACE INTO sync_tombstones SELECT id, 'site_override', old.host, CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) FROM profiles WHERE id = old.profile_id;
     END;",
    "ALTER TABLE extensions ADD COLUMN api_switches TEXT NOT NULL DEFAULT '';",
    // Live items never sync, so they leave no tombstone. The checks run before the delete: after
    // it, a cascade has already removed the live_items row.
    "DROP TRIGGER tabs_sync_delete;
     CREATE TRIGGER tabs_sync_delete BEFORE DELETE ON tabs WHEN old.kind != 'ephemeral'
         AND NOT EXISTS (SELECT 1 FROM live_items WHERE tab_id = old.id AND folder_id IS old.folder_id) BEGIN
         INSERT OR REPLACE INTO sync_tombstones SELECT profile_id, 'tab', old.sync_id, CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) FROM spaces WHERE id = old.space_id AND temporary = 0;
     END;
     CREATE TRIGGER folders_live_delete BEFORE DELETE ON folders BEGIN
         DELETE FROM tabs WHERE folder_id = old.id AND id IN (SELECT tab_id FROM live_items WHERE folder_id = old.id);
     END;
     CREATE TRIGGER tabs_live_move AFTER UPDATE OF folder_id ON tabs WHEN new.folder_id IS NOT old.folder_id BEGIN
         DELETE FROM live_items WHERE tab_id = new.id;
     END;",
    "CREATE TABLE effects (
         id INTEGER PRIMARY KEY,
         source TEXT NOT NULL,
         repo_id INTEGER NOT NULL DEFAULT 0,
         owner_id INTEGER NOT NULL DEFAULT 0,
         tag TEXT NOT NULL DEFAULT '',
         name TEXT NOT NULL,
         author TEXT NOT NULL DEFAULT '',
         version TEXT NOT NULL DEFAULT '',
         kind TEXT NOT NULL,
         css TEXT NOT NULL,
         sha256 TEXT NOT NULL DEFAULT '',
         installed_at INTEGER NOT NULL,
         updated_at INTEGER NOT NULL
     );",
    "CREATE TABLE backdrops (
         id INTEGER PRIMARY KEY,
         source TEXT NOT NULL,
         repo_id INTEGER NOT NULL DEFAULT 0,
         owner_id INTEGER NOT NULL DEFAULT 0,
         tag TEXT NOT NULL DEFAULT '',
         name TEXT NOT NULL,
         author TEXT NOT NULL DEFAULT '',
         version TEXT NOT NULL DEFAULT '',
         css TEXT NOT NULL,
         sha256 TEXT NOT NULL DEFAULT '',
         installed_at INTEGER NOT NULL,
         updated_at INTEGER NOT NULL
     );",
    "CREATE TABLE extension_page_origins (
         profile_id INTEGER NOT NULL REFERENCES profiles(id) ON DELETE CASCADE,
         install_id TEXT NOT NULL,
         origin TEXT NOT NULL,
         PRIMARY KEY (profile_id, install_id, origin)
     );",
    "INSERT INTO settings (key, value) SELECT 'design', CASE value WHEN 'on' THEN 'glass' ELSE 'classic' END FROM settings WHERE key = 'design.liquid'
         ON CONFLICT (key) DO UPDATE SET value = CASE excluded.value WHEN 'glass' THEN 'glass' ELSE settings.value END;
     DELETE FROM settings WHERE key = 'design.liquid';",
    "CREATE TABLE quick_links (
         profile_id INTEGER PRIMARY KEY REFERENCES profiles(id) ON DELETE CASCADE,
         links TEXT NOT NULL
     );",
    "CREATE TABLE easels (
         id INTEGER PRIMARY KEY,
         profile_id INTEGER NOT NULL REFERENCES profiles(id) ON DELETE CASCADE,
         title TEXT NOT NULL,
         updated INTEGER NOT NULL
     );
     CREATE TABLE easel_items (
         id INTEGER PRIMARY KEY AUTOINCREMENT,
         easel_id INTEGER NOT NULL REFERENCES easels(id) ON DELETE CASCADE,
         kind TEXT NOT NULL,
         x REAL NOT NULL,
         y REAL NOT NULL,
         w REAL NOT NULL,
         h REAL NOT NULL,
         text TEXT NOT NULL,
         url TEXT NOT NULL,
         image BLOB
     );",
    "CREATE TABLE calendar_profiles (
         profile_id INTEGER PRIMARY KEY REFERENCES profiles(id) ON DELETE CASCADE
     );",
    "CREATE TABLE site_scripts (
         profile_id INTEGER NOT NULL REFERENCES profiles(id) ON DELETE CASCADE,
         host TEXT NOT NULL,
         js TEXT NOT NULL,
         enabled INTEGER NOT NULL DEFAULT 0,
         PRIMARY KEY (profile_id, host)
     );",
    "CREATE TABLE ai_features (
         profile_id INTEGER NOT NULL REFERENCES profiles(id) ON DELETE CASCADE,
         feature TEXT NOT NULL,
         PRIMARY KEY (profile_id, feature)
     );",
    // `retired_stores` is `browser_core::profiles::RETIRED_STORES`: a trigger lists a store with the
    // delete or change that took its last space, so none is left behind by a crash or a cascade.
    // A tab's saved page state belongs to the store it was made in and never follows it to another.
    "ALTER TABLE spaces ADD COLUMN data_store_uuid TEXT;
     CREATE TRIGGER spaces_store_delete AFTER DELETE ON spaces WHEN old.data_store_uuid IS NOT NULL AND NOT EXISTS (SELECT 1 FROM spaces WHERE data_store_uuid = old.data_store_uuid) BEGIN
         INSERT INTO settings (key, value) VALUES ('retired_stores', old.data_store_uuid) ON CONFLICT (key) DO UPDATE SET value = value || char(10) || excluded.value;
     END;
     CREATE TRIGGER spaces_store_change AFTER UPDATE OF data_store_uuid ON spaces WHEN old.data_store_uuid IS NOT NULL AND new.data_store_uuid IS NOT old.data_store_uuid AND NOT EXISTS (SELECT 1 FROM spaces WHERE data_store_uuid = old.data_store_uuid) BEGIN
         INSERT INTO settings (key, value) VALUES ('retired_stores', old.data_store_uuid) ON CONFLICT (key) DO UPDATE SET value = value || char(10) || excluded.value;
     END;
     CREATE TRIGGER spaces_store_state AFTER UPDATE OF data_store_uuid ON spaces WHEN new.data_store_uuid IS NOT old.data_store_uuid BEGIN
         UPDATE tabs SET interaction_state = NULL WHERE space_id = new.id;
     END;
     CREATE TRIGGER tabs_store_state AFTER UPDATE OF space_id ON tabs WHEN (SELECT data_store_uuid FROM spaces WHERE id = new.space_id) IS NOT (SELECT data_store_uuid FROM spaces WHERE id = old.space_id) BEGIN
         UPDATE tabs SET interaction_state = NULL WHERE id = new.id;
     END;",
    // A profile row owns a random token only for its lifetime. Even an older
    // client deleting the row detaches it. NULL means Keychain cleanup is due.
    "CREATE TABLE password_vaults (
         token TEXT PRIMARY KEY NOT NULL,
         profile_id INTEGER UNIQUE REFERENCES profiles(id) ON DELETE SET NULL
     );",
    "ALTER TABLE tabs ADD COLUMN opened_by_link INTEGER;",
];
const LEVEL_SET: &str = "shield_level_set.";
/// Local metadata excluded from profile export and sync. Vaults have a separate reset path.
#[cfg(test)]
const PROFILE_NEUTRAL: [&str; 7] = ["settings", "themes", "effects", "backdrops", "windows", "sqlite_sequence", "password_vaults"];
/// Every table holding profile data, with the filter that selects one profile's rows.
const PROFILE_TABLES: [(&str, &str); 41] = [
    ("profiles", "id = ?1"),
    ("sync_tombstones", "profile_id = ?1"),
    ("spaces", "profile_id = ?1"),
    ("folders", "space_id IN (SELECT id FROM spaces WHERE profile_id = ?1)"),
    ("groups", "space_id IN (SELECT id FROM spaces WHERE profile_id = ?1)"),
    ("tabs", "space_id IN (SELECT id FROM spaces WHERE profile_id = ?1)"),
    ("history", "profile_id = ?1"),
    ("site_overrides", "profile_id = ?1"),
    ("permissions", "profile_id = ?1"),
    ("downloads", "profile_id = ?1"),
    ("favicons", "profile_id = ?1"),
    ("extensions", "profile_id = ?1"),
    ("bookmarks", "profile_id = ?1"),
    ("site_zoom", "profile_id = ?1"),
    ("muted_sites", "profile_id = ?1"),
    ("paused_sites", "profile_id = ?1"),
    ("extension_permissions", "profile_id = ?1"),
    ("extension_page_origins", "profile_id = ?1"),
    ("shield_stats", "profile_id = ?1"),
    ("history_text", "rowid IN (SELECT id FROM history WHERE profile_id = ?1)"),
    ("shield_daily", "profile_id = ?1"),
    ("shield_sites", "profile_id = ?1"),
    ("site_css", "profile_id = ?1"),
    ("site_dark", "profile_id = ?1"),
    ("site_scripts", "profile_id = ?1"),
    ("ai_features", "profile_id = ?1"),
    ("snapshots", "profile_id = ?1"),
    ("space_rules", "space_id IN (SELECT id FROM spaces WHERE profile_id = ?1)"),
    ("zapped_elements", "profile_id = ?1"),
    ("extension_storage", "profile_id = ?1"),
    ("ai_commands", "profile_id = ?1"),
    ("feature_hints", "profile_id = ?1"),
    ("snippets", "profile_id = ?1"),
    ("notes", "profile_id = ?1"),
    ("chats", "profile_id = ?1"),
    ("cert_exceptions", "profile_id = ?1"),
    ("live_items", "folder_id IN (SELECT id FROM folders WHERE space_id IN (SELECT id FROM spaces WHERE profile_id = ?1))"),
    ("quick_links", "profile_id = ?1"),
    ("easels", "profile_id = ?1"),
    ("easel_items", "easel_id IN (SELECT id FROM easels WHERE profile_id = ?1)"),
    ("calendar_profiles", "profile_id = ?1"),
];
/// Sites kept per profile for the privacy report's list.
const MAX_SHIELD_SITES: i64 = 200;
pub const SHIELD_SITES: &str = "shield_sites";
/// Bytes of page text kept per URL for full-text history search.
pub const MAX_HISTORY_TEXT: usize = 4096;

/// The longest start of `text` that `Store::set_history_text` keeps, cut at a character boundary.
pub fn clip_history_text(text: &str) -> &str {
    let mut end = text.len().min(MAX_HISTORY_TEXT);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}
pub const MAX_AI_TEMPLATE: usize = 4096;
pub const MAX_AI_NAME: usize = 64;
/// The longest snippet text kept, in bytes, and the longest snippet name.
pub const MAX_SNIPPET: usize = 16 * 1024;
pub const MAX_SNIPPET_NAME: usize = 32;

/// A snippet name: 1 to `MAX_SNIPPET_NAME` lowercase ASCII letters, digits, `-` or `_`.
pub fn valid_snippet_name(name: &str) -> bool {
    !name.is_empty() && name.len() <= MAX_SNIPPET_NAME && name.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
}
pub const MAX_QUICK_LINKS: usize = 8;
/// The longest note title kept, in characters, the longest note text, in bytes, and the most notes a
/// profile keeps.
pub const MAX_NOTE_TITLE: usize = 200;
pub const MAX_NOTE: usize = 64 * 1024;
pub const MAX_NOTES: usize = 1000;
/// The most easels a profile keeps, the most items one easel holds, the longest easel title in
/// characters, the most bytes of a note or caption, of a clip's PNG and of its page address, and
/// the canvas an item stays inside, in points.
pub const MAX_EASELS: usize = 100;
pub const MAX_EASEL_ITEMS: usize = 500;
pub const MAX_EASEL_TITLE: usize = 200;
pub const MAX_EASEL_TEXT: usize = 16 * 1024;
pub const MAX_CLIP: usize = 4 * 1024 * 1024;
pub const MAX_CLIP_URL: usize = 2048;
/// The most clips of one easel that are live.
pub const MAX_LIVE_CLIPS: usize = 6;
pub const EASEL_CANVAS: (f32, f32) = (4000., 3000.);
pub const MIN_EASEL_ITEM: f32 = 40.;
/// The most chats a profile keeps and the most bytes one chat's turns and sources take.
pub const MAX_CHATS: usize = 200;
pub const MAX_CHAT: usize = 1024 * 1024;
/// What `rename_chat` refuses when the profile has no such chat, as opposed to a bad title.
pub const MISSING_CHAT: &str = "missing chat";

/// The most CSS one site may keep, in bytes.
pub const MAX_SITE_CSS: usize = 64 * 1024;
/// The most JavaScript one site's script may hold, in bytes.
pub const MAX_SITE_SCRIPT: usize = 64 * 1024;

fn site_script_input(host: &str, js: &str) -> Result<()> {
    if js.len() > MAX_SITE_SCRIPT {
        return Err(Error::Invalid("site script over 64 KiB"));
    }
    if host.is_empty() || host.ends_with('.') || !host.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'.' | b'-' | b'_')) {
        return Err(Error::Invalid("site scripts need a host name"));
    }
    Ok(())
}
/// The largest theme file kept, in bytes (`browser_core::theme::MAX_THEME_BYTES`).
pub const MAX_THEME_CSS: usize = 256 * 1024;
const THEME_COLUMNS: &str = "id, source, repo_id, owner_id, tag, name, version, scheme, css, sha256, page_css, installed_at";
/// The largest effect file kept, in bytes (`browser_core::effect_file::MAX_EFFECT_BYTES`).
pub const MAX_EFFECT_CSS: usize = 16 * 1024;
const EFFECT_COLUMNS: &str = "id, source, repo_id, owner_id, tag, name, author, version, kind, css, sha256, installed_at, updated_at";
/// The largest backdrop file kept, in bytes (`browser_core::backdrop_file::MAX_BACKDROP_BYTES`).
pub const MAX_BACKDROP_CSS: usize = 256 * 1024;
const BACKDROP_COLUMNS: &str = "id, source, repo_id, owner_id, tag, name, author, version, css, sha256, installed_at, updated_at";
/// Kept by "Delete everything": the data goes, the installs stay.
const KEPT_ON_RESET: [&str; 1] = ["extensions"];
const EXTENSION_COLUMNS: &str = "profile_id, install_id, source, path, name, version, sha256, archive_sha256, permissions, enabled, all_sites, owner_id, asset, release_tag, tarn_runtime, api_switches";
const SPACE_COLUMNS: &str = "id, profile_id, name, icon, position, color, schedule_days, schedule_start, schedule_end, hidden, theme_id, data_store_uuid";
/// Leaves out the saved page state, which can be large; `interaction_state` reads it for one tab.
const TAB_COLUMNS: &str = "id, space_id, folder_id, kind, url, title, position, last_active, group_id, pinned_url, custom_title, web_engine";

#[derive(Debug)]
pub enum Error {
    Sql(rusqlite::Error),
    Io(std::io::Error),
    Invalid(&'static str),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Sql(e) => write!(f, "database: {e}"),
            Error::Io(e) => write!(f, "io: {e}"),
            Error::Invalid(what) => write!(f, "invalid: {what}"),
        }
    }
}

impl std::error::Error for Error {}

impl From<rusqlite::Error> for Error {
    fn from(e: rusqlite::Error) -> Self {
        Error::Sql(e)
    }
}

impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Self {
        Error::Io(e)
    }
}

pub type Result<T> = std::result::Result<T, Error>;

/// The temporary spaces of an agent's window in the user's profile and of a mini window; they and
/// their tabs end with the window, a crash included.
pub const AGENT_SPACE: &str = "Agent";
pub const MINI_SPACE: &str = "Mini Window";

pub struct Store {
    conn: Connection,
    settings_rev: std::sync::atomic::AtomicU64,
    chats_rev: std::sync::atomic::AtomicU64,
    history_revs: std::sync::Mutex<std::collections::HashMap<Id, u64>>,
}

impl Store {
    pub fn open(dir: &Path) -> Result<Self> {
        let path = dir.join("tarn.db");
        // Windows: the data folder lives under the user's Local AppData, whose inherited ACL
        // already admits only the user, SYSTEM and Administrators.
        #[cfg(unix)]
        {
            DirBuilder::new().recursive(true).mode(0o700).create(dir)?;
            fs::set_permissions(dir, Permissions::from_mode(0o700))?;
            OpenOptions::new().create(true).append(true).mode(0o600).open(&path)?;
            fs::set_permissions(&path, Permissions::from_mode(0o600))?;
        }
        #[cfg(not(unix))]
        {
            DirBuilder::new().recursive(true).create(dir)?;
            OpenOptions::new().create(true).append(true).open(&path)?;
        }
        let conn = Connection::open(&path)?;
        conn.busy_timeout(std::time::Duration::from_secs(5))?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        // Safe in WAL mode: a crash can lose the last commits but never corrupts the database,
        // and writes stop paying an fsync each.
        conn.pragma_update(None, "synchronous", "NORMAL")?;
        Self::init(conn)
    }

    pub(crate) fn conn(&self) -> &Connection {
        &self.conn
    }

    pub fn open_in_memory() -> Result<Self> {
        Self::init(Connection::open_in_memory()?)
    }

    /// False for the in-memory stand-in `Core::open` uses when the database cannot be opened.
    pub fn on_disk(&self) -> bool {
        self.conn.path().is_some_and(|p| !p.is_empty())
    }

    fn init(conn: Connection) -> Result<Self> {
        conn.pragma_update(None, "foreign_keys", true)?;
        conn.pragma_update(None, "temp_store", "MEMORY")?;
        conn.pragma_update(None, "secure_delete", true)?;
        let mut store = Store { conn, settings_rev: Default::default(), chats_rev: Default::default(), history_revs: Default::default() };
        store.migrate()?;
        Ok(store)
    }

    fn migrate(&mut self) -> Result<()> {
        let version: i64 = self.conn.pragma_query_value(None, "user_version", |r| r.get(0))?;
        let tx = self.conn.transaction()?;
        for (i, sql) in (0..).zip(MIGRATIONS).skip(version as usize) {
            tx.execute_batch(sql)?;
            tx.pragma_update(None, "user_version", i + 1i64)?;
        }
        tx.commit()?;
        Ok(())
    }

    pub fn create_profile(&self, name: &str, data_store_uuid: &str, is_private: bool) -> Result<Profile> {
        self.conn.execute(
            "INSERT INTO profiles (name, data_store_uuid, is_private, created_at) VALUES (?1, ?2, ?3, ?4)",
            params![name, data_store_uuid, is_private, now_ms()],
        )?;
        self.settings_changed();
        self.profile(self.conn.last_insert_rowid())
    }

    /// Creates the first profile with its first space and `settings`, all or nothing.
    pub fn create_first_profile(&self, name: &str, data_store_uuid: &str, space: &str, settings: &[(&str, &str)]) -> Result<Profile> {
        self.batch(|s| {
            let profile = s.create_profile(name, data_store_uuid, false)?;
            s.create_space(profile.id, space, "")?;
            for (key, value) in settings {
                s.set_setting(key, value)?;
            }
            Ok(profile)
        })
    }

    pub fn profile(&self, id: Id) -> Result<Profile> {
        Ok(self.conn.query_row(
            "SELECT id, name, data_store_uuid, shield_level, ai_enabled, is_private, is_dev, color FROM profiles WHERE id = ?1",
            [id],
            profile_row,
        )?)
    }

    pub fn profiles(&self) -> Result<Vec<Profile>> {
        let mut stmt = self.conn.prepare("SELECT id, name, data_store_uuid, shield_level, ai_enabled, is_private, is_dev, color FROM profiles ORDER BY id")?;
        let rows = stmt.query_map([], profile_row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Raises a private profile to `level`; false when it is that strict already or its level was set
    /// with `set_profile_shield_level`, which stands.
    pub fn raise_private_level(&self, id: Id, level: ShieldLevel) -> Result<bool> {
        let profile = self.profile(id)?;
        if !profile.is_private || profile.shield_level >= level || self.setting(&format!("{LEVEL_SET}{}", profile.data_store_uuid))?.is_some() {
            return Ok(false);
        }
        self.conn.execute("UPDATE profiles SET shield_level = ?2 WHERE id = ?1", params![id, level.as_str()])?;
        self.settings_changed();
        Ok(true)
    }

    pub fn set_profile_shield_level(&self, id: Id, level: ShieldLevel) -> Result<()> {
        self.conn.execute(
            "INSERT OR IGNORE INTO settings (key, value) SELECT ?2 || data_store_uuid, '1' FROM profiles WHERE id = ?1 AND is_private",
            params![id, LEVEL_SET],
        )?;
        self.conn.execute("UPDATE profiles SET shield_level = ?2 WHERE id = ?1", params![id, level.as_str()])?;
        self.settings_changed();
        Ok(())
    }

    /// Whether the sidebar calendar is on in the profile; off until `set_calendar` turns it on.
    pub fn calendar_on(&self, profile_id: Id) -> Result<bool> {
        Ok(self.conn.query_row("SELECT EXISTS (SELECT 1 FROM calendar_profiles WHERE profile_id = ?1)", [profile_id], |r| r.get(0))?)
    }

    /// Turns the sidebar calendar on or off in the profile; refused for a private profile.
    pub fn set_calendar(&self, profile_id: Id, on: bool) -> Result<()> {
        if !on {
            self.conn.execute("DELETE FROM calendar_profiles WHERE profile_id = ?1", [profile_id])?;
        } else {
            let added = self
                .conn
                .execute("INSERT OR IGNORE INTO calendar_profiles (profile_id) SELECT id FROM profiles WHERE id = ?1 AND NOT is_private", [profile_id])?;
            if added == 0 && !self.calendar_on(profile_id)? {
                return Err(Error::Invalid("calendar"));
            }
        }
        self.settings_changed();
        Ok(())
    }

    pub fn set_profile_ai(&self, id: Id, enabled: bool) -> Result<()> {
        self.conn.execute("UPDATE profiles SET ai_enabled = ?2 WHERE id = ?1", params![id, enabled])?;
        self.settings_changed();
        Ok(())
    }

    pub fn create_dev_profile(&self, data_store_uuid: &str) -> Result<(Profile, Space)> {
        let tx = self.conn.unchecked_transaction()?;
        tx.execute(
            "INSERT INTO profiles (name, data_store_uuid, is_private, is_dev, created_at) VALUES ('Developer', ?1, 0, 1, ?2)",
            params![data_store_uuid, now_ms()],
        )?;
        let id = tx.last_insert_rowid();
        tx.execute("INSERT INTO spaces (profile_id, name, icon, position) VALUES (?1, 'Dev', '', 0)", [id])?;
        tx.commit()?;
        let space = self.spaces(id)?.into_iter().next().ok_or(Error::Invalid("space"))?;
        self.settings_changed();
        Ok((self.profile(id)?, space))
    }

    /// The profile's Shield card: its creation time and local counters, with a random design
    /// value picked on first use and again after "Delete everything".
    pub fn shield_stats(&self, profile_id: Id) -> Result<ShieldStats> {
        self.conn
            .execute("INSERT OR IGNORE INTO shield_stats (profile_id, seed) SELECT id, random() & 0x7fffffffffff FROM profiles WHERE id = ?1", [profile_id])?;
        Ok(self.conn.query_row(
            "SELECT p.created_at, s.seed, s.tracking_params, s.https_upgrades, s.local_blocked
             FROM profiles p JOIN shield_stats s ON s.profile_id = p.id WHERE p.id = ?1",
            [profile_id],
            |r| Ok(ShieldStats { created_at: r.get(0)?, seed: r.get(1)?, tracking_params: r.get(2)?, https_upgrades: r.get(3)?, local_blocked: r.get(4)? }),
        )?)
    }

    /// Adds `n` to the counter's total, to today's bucket (local time) and, with `host`, to that
    /// site's total; every profile's buckets older than the last seven days are dropped.
    pub fn count(&self, profile_id: Id, counter: Counter, n: i64, host: Option<&str>) -> Result<()> {
        self.count_many(profile_id, counter, &[(host, n)])
    }

    pub fn count_many(&self, profile_id: Id, counter: Counter, items: &[(Option<&str>, i64)]) -> Result<()> {
        if items.is_empty() {
            return Ok(());
        }
        let column = counter.column();
        let total: i64 = items.iter().map(|(_, n)| n).sum();
        let tx = self.conn.unchecked_transaction()?;
        tx.execute(
            &format!(
                "INSERT INTO shield_stats (profile_id, seed, {column}) SELECT id, random() & 0x7fffffffffff, ?2 FROM profiles WHERE id = ?1
                 ON CONFLICT(profile_id) DO UPDATE SET {column} = {column} + ?2"
            ),
            params![profile_id, total],
        )?;
        tx.execute(
            "INSERT INTO shield_daily (profile_id, day, counter, n) SELECT id, date('now', 'localtime'), ?2, ?3 FROM profiles WHERE id = ?1
             ON CONFLICT DO UPDATE SET n = n + excluded.n",
            params![profile_id, column, total],
        )?;
        tx.execute("DELETE FROM shield_daily WHERE day < date('now', 'localtime', '-6 days')", [])?;
        let mut sites = false;
        let keep_sites = self.setting(SHIELD_SITES)?.as_deref() != Some("off");
        for (host, n) in if keep_sites { items } else { &[] } {
            let Some(host) = host.filter(|h| !h.is_empty() && h.len() <= 253) else { continue };
            tx.execute(
                "INSERT INTO shield_sites (profile_id, host, n) SELECT id, ?2, ?3 FROM profiles WHERE id = ?1
                 ON CONFLICT DO UPDATE SET n = n + excluded.n",
                params![profile_id, host, n],
            )?;
            sites = true;
        }
        if sites {
            // A page can choose the hosts it is upgraded to, so only the busiest sites are kept.
            tx.execute(
                "DELETE FROM shield_sites WHERE profile_id = ?1 AND host NOT IN
                 (SELECT host FROM shield_sites WHERE profile_id = ?1 ORDER BY n DESC, host LIMIT ?2)",
                params![profile_id, MAX_SHIELD_SITES],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    /// The sites with the most protections, most first.
    pub fn shield_sites(&self, profile_id: Id, limit: usize) -> Result<Vec<(String, i64)>> {
        let mut stmt = self.conn.prepare("SELECT host, n FROM shield_sites WHERE profile_id = ?1 ORDER BY n DESC, host LIMIT ?2")?;
        let rows = stmt.query_map(params![profile_id, limit as i64], |r| Ok((r.get(0)?, r.get(1)?)))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn clear_shield_sites(&self) -> Result<()> {
        self.conn.execute("DELETE FROM shield_sites", [])?;
        self.checkpoint().ok();
        Ok(())
    }

    pub fn shield_site_total(&self, profile_id: Id, host: &str) -> Result<i64> {
        let n = self.conn.query_row("SELECT n FROM shield_sites WHERE profile_id = ?1 AND host = ?2", params![profile_id, host], |r| r.get(0)).optional()?;
        Ok(n.unwrap_or(0))
    }

    /// The last seven days (local time), oldest first, each with its counts; days without any are zero.
    pub fn shield_week(&self, profile_id: Id) -> Result<Vec<ShieldDay>> {
        let mut stmt = self.conn.prepare(
            "WITH RECURSIVE days(i, day) AS (
                 SELECT 0, date('now', 'localtime', '-6 days') UNION ALL SELECT i + 1, date(day, '+1 day') FROM days WHERE i < 6
             )
             SELECT days.day,
                 COALESCE(SUM(CASE WHEN d.counter = 'tracking_params' THEN d.n END), 0),
                 COALESCE(SUM(CASE WHEN d.counter = 'https_upgrades' THEN d.n END), 0),
                 COALESCE(SUM(CASE WHEN d.counter = 'local_blocked' THEN d.n END), 0),
                 COALESCE(SUM(CASE WHEN d.counter = 'listed_stopped' THEN d.n END), 0),
                 COALESCE(SUM(CASE WHEN d.counter = 'popups_blocked' THEN d.n END), 0),
                 COALESCE(SUM(CASE WHEN d.counter = 'chromium_requests' THEN d.n END), 0)
             FROM days LEFT JOIN shield_daily d ON d.profile_id = ?1 AND d.day = days.day
             GROUP BY days.day ORDER BY days.day",
        )?;
        let rows = stmt.query_map([profile_id], |r| {
            Ok(ShieldDay {
                day: r.get(0)?,
                tracking_params: r.get(1)?,
                https_upgrades: r.get(2)?,
                local_blocked: r.get(3)?,
                listed_stopped: r.get(4)?,
                popups_blocked: r.get(5)?,
                chromium_requests: r.get(6)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn new_shield_design(&self, profile_id: Id) -> Result<()> {
        self.shield_stats(profile_id)?;
        self.conn.execute("UPDATE shield_stats SET seed = random() & 0x7fffffffffff WHERE profile_id = ?1", [profile_id])?;
        Ok(())
    }

    pub fn password_vault(&self, id: Id) -> Result<Option<String>> {
        Ok(self.conn.query_row("SELECT token FROM password_vaults WHERE profile_id = ?1", [id], |r| r.get(0)).optional()?)
    }

    pub fn bind_password_vault(&self, id: Id, token: &str) -> Result<()> {
        self.conn.execute(
            "INSERT INTO password_vaults (profile_id, token)
             SELECT id, ?2 FROM profiles WHERE id = ?1 AND is_private = 0 AND is_dev = 0
             ON CONFLICT(profile_id) DO NOTHING",
            params![id, token],
        )?;
        Ok(())
    }

    pub fn retired_password_vaults(&self) -> Result<Vec<String>> {
        let mut stmt = self.conn.prepare("SELECT token FROM password_vaults WHERE profile_id IS NULL")?;
        let rows = stmt.query_map([], |r| r.get(0))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn forget_retired_password_vault(&self, token: &str) -> Result<()> {
        self.conn.execute("DELETE FROM password_vaults WHERE token = ?1 AND profile_id IS NULL", [token])?;
        Ok(())
    }

    pub fn delete_profile(&self, id: Id) -> Result<()> {
        self.conn.execute("DELETE FROM profiles WHERE id = ?1", [id])?;
        self.settings_changed();
        self.checkpoint().ok();
        Ok(())
    }

    pub fn create_space(&self, profile_id: Id, name: &str, icon: &str) -> Result<Space> {
        self.conn.execute(
            "INSERT INTO spaces (profile_id, name, icon, position)
             VALUES (?1, ?2, ?3, (SELECT COALESCE(MAX(position) + 1, 0) FROM spaces WHERE profile_id = ?1))",
            params![profile_id, name, icon],
        )?;
        Ok(self.conn.query_row(&format!("SELECT {SPACE_COLUMNS} FROM spaces WHERE id = ?1"), [self.conn.last_insert_rowid()], space_row)?)
    }

    pub fn spaces(&self, profile_id: Id) -> Result<Vec<Space>> {
        let mut stmt = self.conn.prepare(&format!("SELECT {SPACE_COLUMNS} FROM spaces WHERE profile_id = ?1 AND temporary = 0 ORDER BY position"))?;
        let rows = stmt.query_map([profile_id], space_row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// `data_store` is the store of the space its tabs come from (`Space::data_store_uuid`).
    pub fn create_temporary_space(&self, profile_id: Id, name: &str, data_store: Option<&str>) -> Result<Space> {
        self.conn.execute(
            "INSERT INTO spaces (profile_id, name, position, temporary, data_store_uuid) VALUES (?1, ?2, 0, 1, ?3)",
            params![profile_id, name, data_store],
        )?;
        self.temporary_space(self.conn.last_insert_rowid())
    }

    pub fn every_space(&self, profile_id: Id) -> Result<Vec<Space>> {
        let mut stmt = self.conn.prepare(&format!("SELECT {SPACE_COLUMNS} FROM spaces WHERE profile_id = ?1 ORDER BY temporary, position"))?;
        let rows = stmt.query_map([profile_id], space_row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn temporary_space(&self, id: Id) -> Result<Space> {
        Ok(self.conn.query_row(&format!("SELECT {SPACE_COLUMNS} FROM spaces WHERE id = ?1 AND temporary = 1"), [id], space_row)?)
    }

    /// At launch: gives a temporary space no saved window shows a window again if it holds tabs, which
    /// only a crash leaves behind, and deletes the empty ones and those that end with their window.
    pub fn settle_temporary_spaces(&self) -> Result<()> {
        self.conn.execute(
            "INSERT INTO windows (x, y, width, height, space_id, active_tab_id, position)
             SELECT 60, 60, 1280, 820, s.id, (SELECT id FROM tabs WHERE space_id = s.id ORDER BY last_active DESC, id DESC LIMIT 1),
                    (SELECT COALESCE(MAX(position) + 1, 0) FROM windows) + ROW_NUMBER() OVER (ORDER BY s.id) - 1
             FROM spaces s
             WHERE s.temporary = 1 AND s.name NOT IN (?1, ?2) AND EXISTS (SELECT 1 FROM tabs WHERE space_id = s.id)
               AND s.id NOT IN (SELECT space_id FROM windows WHERE space_id IS NOT NULL)",
            [AGENT_SPACE, MINI_SPACE],
        )?;
        let deleted =
            self.conn.execute("DELETE FROM spaces WHERE temporary = 1 AND id NOT IN (SELECT space_id FROM windows WHERE space_id IS NOT NULL)", [])?;
        if deleted > 0 {
            self.checkpoint().ok();
        }
        Ok(())
    }

    pub fn delete_space(&self, id: Id) -> Result<()> {
        self.conn.execute("DELETE FROM spaces WHERE id = ?1", [id])?;
        self.checkpoint().ok();
        Ok(())
    }

    pub fn space_rules(&self) -> Result<Vec<SpaceRule>> {
        let mut stmt = self.conn.prepare("SELECT id, host_pattern, space_id FROM space_rules ORDER BY host_pattern")?;
        let rows = stmt.query_map([], |r| Ok(SpaceRule { id: r.get(0)?, host_pattern: r.get(1)?, space_id: r.get(2)? }))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Sends `host_pattern` (a host, or `*.host` for it and its subdomains) to `space_id`,
    /// replacing any rule for the same pattern.
    pub fn set_space_rule(&self, host_pattern: &str, space_id: Id) -> Result<()> {
        let pattern = host_pattern.to_ascii_lowercase();
        let host = pattern.strip_prefix("*.").unwrap_or(&pattern);
        let label_ok = |l: &str| !l.is_empty() && l.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-');
        if host.len() > 253 || !host.split('.').all(label_ok) {
            return Err(Error::Invalid("host pattern"));
        }
        self.conn.execute(
            "INSERT INTO space_rules (host_pattern, space_id) VALUES (?1, ?2)
             ON CONFLICT (host_pattern) DO UPDATE SET space_id = excluded.space_id",
            params![pattern, space_id],
        )?;
        Ok(())
    }

    pub fn delete_space_rule(&self, id: Id) -> Result<()> {
        self.conn.execute("DELETE FROM space_rules WHERE id = ?1", [id])?;
        Ok(())
    }

    pub fn create_folder(&self, space_id: Id, parent_id: Option<Id>, name: &str) -> Result<Folder> {
        self.conn.execute(
            "INSERT INTO folders (space_id, parent_id, name, position)
             VALUES (?1, ?2, ?3, (SELECT COALESCE(MAX(position) + 1, 0) FROM folders
                                  WHERE space_id = ?1 AND parent_id IS ?2))",
            params![space_id, parent_id, name],
        )?;
        Ok(self.conn.query_row(
            "SELECT id, space_id, parent_id, name, position, icon, live_source FROM folders WHERE id = ?1",
            [self.conn.last_insert_rowid()],
            folder_row,
        )?)
    }

    pub fn folders(&self, space_id: Id) -> Result<Vec<Folder>> {
        let mut stmt = self
            .conn
            .prepare("SELECT id, space_id, parent_id, name, position, icon, live_source FROM folders WHERE space_id = ?1 ORDER BY parent_id, position")?;
        let rows = stmt.query_map([space_id], folder_row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Moves a folder to the end of `parent_id` in its space; refused for a folder of another
    /// space or one inside the moved folder, so folders never form a cycle.
    pub fn move_folder(&self, id: Id, parent_id: Option<Id>) -> Result<()> {
        let changed = self.conn.execute(
            "UPDATE folders SET parent_id = ?2,
                 position = (SELECT COALESCE(MAX(f.position) + 1, 0) FROM folders f WHERE f.space_id = folders.space_id AND f.parent_id IS ?2)
             WHERE id = ?1 AND (?2 IS NULL OR (
                 EXISTS (SELECT 1 FROM folders p WHERE p.id = ?2 AND p.space_id = folders.space_id)
                 AND ?2 NOT IN (WITH RECURSIVE inside(id) AS (SELECT ?1 UNION ALL SELECT f.id FROM folders f JOIN inside ON f.parent_id = inside.id)
                                SELECT id FROM inside)))",
            params![id, parent_id],
        )?;
        if changed == 0 {
            return Err(Error::Invalid("folder"));
        }
        Ok(())
    }

    /// Moves a folder to `index` among the folders of `parent_id`; refused as `move_folder` is.
    pub fn move_folder_to(&self, id: Id, parent_id: Option<Id>, index: usize) -> Result<()> {
        self.batch(|s| {
            s.move_folder(id, parent_id)?;
            let mut ids: Vec<Id> = {
                let space = "space_id = (SELECT space_id FROM folders WHERE id = ?1)";
                let mut stmt = s.conn.prepare(&format!("SELECT id FROM folders WHERE {space} AND parent_id IS ?2 AND id != ?1 ORDER BY position"))?;
                stmt.query_map(params![id, parent_id], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?
            };
            ids.insert(index.min(ids.len()), id);
            for (position, folder) in ids.iter().enumerate() {
                s.conn.execute("UPDATE folders SET position = ?2 WHERE id = ?1", params![folder, position as i64])?;
            }
            Ok(())
        })
    }

    pub fn delete_folder(&self, id: Id) -> Result<()> {
        self.conn.execute("DELETE FROM folders WHERE id = ?1", [id])?;
        Ok(())
    }

    pub fn create_tab(&self, space_id: Id, kind: TabKind, folder_id: Option<Id>, url: &str, title: &str) -> Result<Tab> {
        self.conn.execute(
            "INSERT INTO tabs (space_id, folder_id, kind, url, title, position, pinned_url)
             VALUES (?1, ?2, ?3, ?4, ?5, (SELECT COALESCE(MAX(position) + 1, 0) FROM tabs
                                          WHERE space_id = ?1 AND kind = ?3 AND folder_id IS ?2),
                     CASE WHEN ?3 != 'ephemeral' THEN ?4 END)",
            params![space_id, folder_id, kind.as_str(), url, title],
        )?;
        self.tab(self.conn.last_insert_rowid())
    }

    pub fn tab(&self, id: Id) -> Result<Tab> {
        Ok(self.conn.prepare_cached(&format!("SELECT {TAB_COLUMNS} FROM tabs WHERE id = ?1"))?.query_row([id], tab_row)?)
    }

    /// Ids of every stored tab, for checking many tabs at once.
    pub fn tab_ids(&self) -> Result<HashSet<Id>> {
        let mut stmt = self.conn.prepare_cached("SELECT id FROM tabs")?;
        let rows = stmt.query_map([], |r| r.get(0))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn tabs(&self, space_id: Id) -> Result<Vec<Tab>> {
        let mut stmt = self.conn.prepare_cached(&format!("SELECT {TAB_COLUMNS} FROM tabs WHERE space_id = ?1 ORDER BY kind, folder_id, position"))?;
        let rows = stmt.query_map([space_id], tab_row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Moves a tab into the zone `(kind, folder_id)` of its space at `index`, renumbering both zones;
    /// refused for a folder of another space.
    pub fn move_tab(&self, id: Id, kind: TabKind, folder_id: Option<Id>, index: usize) -> Result<()> {
        self.move_tab_to(id, kind, folder_id, index, None)
    }

    pub fn move_tab_to(&self, id: Id, kind: TabKind, folder_id: Option<Id>, index: usize, group: Option<Option<Id>>) -> Result<()> {
        let tx = self.conn.unchecked_transaction()?;
        let (space_id, old_kind, old_folder): (Id, String, Option<Id>) =
            tx.query_row("SELECT space_id, kind, folder_id FROM tabs WHERE id = ?1", [id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
        if let Some(folder) = folder_id
            && !tx.query_row("SELECT EXISTS (SELECT 1 FROM folders WHERE id = ?1 AND space_id = ?2)", params![folder, space_id], |r| r.get::<_, bool>(0))?
        {
            return Err(Error::Invalid("folder"));
        }
        tx.execute(
            "UPDATE tabs SET kind = ?2, folder_id = ?3, group_id = CASE WHEN ?2 = 'ephemeral' THEN group_id END,
                             pinned_url = CASE WHEN ?2 != 'ephemeral' THEN COALESCE(pinned_url, url) END
             WHERE id = ?1",
            params![id, kind.as_str(), folder_id],
        )?;
        if let Some(group) = group
            && tx.execute(
                "UPDATE tabs SET group_id = ?2 WHERE id = ?1 AND kind = 'ephemeral'
                 AND (?2 IS NULL OR space_id = (SELECT space_id FROM groups WHERE id = ?2))",
                params![id, group],
            )? == 0
        {
            return Err(Error::Invalid("tab group"));
        }
        let zone_ids = |kind: &str, folder: Option<Id>| -> rusqlite::Result<Vec<Id>> {
            let mut stmt = tx.prepare(
                "SELECT id FROM tabs WHERE space_id = ?1 AND kind = ?2 AND folder_id IS ?3 AND id != ?4
                 ORDER BY position",
            )?;
            let rows = stmt.query_map(params![space_id, kind, folder, id], |r| r.get(0))?;
            rows.collect()
        };
        let mut target = zone_ids(kind.as_str(), folder_id)?;
        target.insert(index.min(target.len()), id);
        let source = zone_ids(&old_kind, old_folder)?;
        let mut renumber = tx.prepare("UPDATE tabs SET position = ?2 WHERE id = ?1")?;
        for zone in [&source, &target] {
            for (pos, tab_id) in zone.iter().enumerate() {
                renumber.execute(params![tab_id, pos as i64])?;
            }
        }
        drop(renumber);
        tx.commit()?;
        Ok(())
    }

    /// The page state kept for another address goes, so it never brings that one back.
    pub fn update_tab_page(&self, id: Id, url: &str, title: &str) -> Result<()> {
        self.conn.execute(
            "UPDATE tabs SET url = ?2, title = ?3, interaction_state = CASE WHEN url = ?2 THEN interaction_state END WHERE id = ?1",
            params![id, url, title],
        )?;
        Ok(())
    }

    pub fn set_tab_title(&self, id: Id, title: &str) -> Result<()> {
        self.conn.execute("UPDATE tabs SET title = ?2 WHERE id = ?1", params![id, title])?;
        Ok(())
    }

    pub fn mark_tab_page_seen(&self, id: Id) -> Result<bool> {
        Ok(self.conn.execute("UPDATE tabs SET page_seen = 1 WHERE id = ?1 AND page_seen = 0", [id])? == 1)
    }

    /// Where that is not known, whether the tab never showed a page.
    pub fn opened_by_link(&self, id: Id) -> Result<bool> {
        Ok(self.conn.query_row("SELECT COALESCE(opened_by_link, page_seen = 0) FROM tabs WHERE id = ?1", [id], |r| r.get(0))?)
    }

    pub fn set_opened_by_link(&self, id: Id, link: bool) -> Result<()> {
        self.conn.execute("UPDATE tabs SET opened_by_link = ?2 WHERE id = ?1 AND opened_by_link IS NOT ?2", params![id, link])?;
        Ok(())
    }

    /// Whether the link is a localhost one of another app that the setting let through.
    pub fn opened_by_app(&self, id: Id) -> Result<bool> {
        Ok(self.conn.query_row("SELECT opened_by_link IS ?2 FROM tabs WHERE id = ?1", [id, OPENED_BY_APP], |r| r.get(0))?)
    }

    pub fn set_opened_by_app(&self, id: Id) -> Result<()> {
        self.conn.execute("UPDATE tabs SET opened_by_link = ?2 WHERE id = ?1", [id, OPENED_BY_APP])?;
        Ok(())
    }

    /// Only pinned tabs and tiles keep a pinned URL.
    pub fn set_pinned_url(&self, id: Id, url: &str) -> Result<()> {
        self.conn.execute("UPDATE tabs SET pinned_url = ?2 WHERE id = ?1 AND kind != 'ephemeral'", params![id, url])?;
        Ok(())
    }

    /// For a tab pinned before its page was shown.
    pub fn clear_pinned_url(&self, id: Id) -> Result<()> {
        self.conn.execute("UPDATE tabs SET pinned_url = NULL WHERE id = ?1", [id])?;
        Ok(())
    }

    /// An empty title shows the page's own title again.
    pub fn set_tab_custom_title(&self, id: Id, title: &str) -> Result<()> {
        self.conn.execute("UPDATE tabs SET custom_title = ?2 WHERE id = ?1", params![id, title])?;
        Ok(())
    }

    pub fn set_tab_web_engine(&self, id: Id, engine: Option<WebEngine>) -> Result<()> {
        self.conn.execute("UPDATE tabs SET web_engine = ?2 WHERE id = ?1", params![id, engine.map(WebEngine::as_str)])?;
        Ok(())
    }

    pub fn interaction_state(&self, id: Id) -> Result<Option<Vec<u8>>> {
        Ok(self.conn.query_row("SELECT interaction_state FROM tabs WHERE id = ?1", [id], |r| r.get(0))?)
    }

    pub fn set_interaction_state(&self, id: Id, state: Option<&[u8]>) -> Result<()> {
        self.conn.execute("UPDATE tabs SET interaction_state = ?2 WHERE id = ?1", params![id, state])?;
        Ok(())
    }

    /// The tabs of a profile that keep a page state, with it.
    pub fn interaction_states(&self, profile_id: Id) -> Result<Vec<(Id, Vec<u8>)>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, interaction_state FROM tabs WHERE interaction_state IS NOT NULL AND space_id IN (SELECT id FROM spaces WHERE profile_id = ?1)",
        )?;
        let states = stmt.query_map([profile_id], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<rusqlite::Result<_>>()?;
        Ok(states)
    }

    pub fn clear_interaction_states(&self, profile_id: Id) -> Result<()> {
        self.conn.execute("UPDATE tabs SET interaction_state = NULL WHERE space_id IN (SELECT id FROM spaces WHERE profile_id = ?1)", [profile_id])?;
        Ok(())
    }

    pub fn touch_tab(&self, id: Id, at: i64) -> Result<()> {
        self.conn.execute("UPDATE tabs SET last_active = ?2 WHERE id = ?1", params![id, at])?;
        Ok(())
    }

    /// Moves a tab to the end of its zone's top level in another space, keeping its saved state,
    /// custom title and pinned URL; it leaves its folder and group behind.
    pub fn move_tab_to_space(&self, id: Id, space_id: Id) -> Result<()> {
        self.conn.execute(
            "UPDATE tabs SET space_id = ?2, folder_id = NULL, group_id = NULL,
                 position = (SELECT COALESCE(MAX(t.position) + 1, 0) FROM tabs t
                             WHERE t.space_id = ?2 AND t.kind = tabs.kind AND t.folder_id IS NULL)
             WHERE id = ?1",
            params![id, space_id],
        )?;
        Ok(())
    }

    pub fn delete_tab(&self, id: Id) -> Result<()> {
        self.conn.execute("DELETE FROM tabs WHERE id = ?1", [id])?;
        Ok(())
    }

    pub fn set_profile(&self, id: Id, name: &str, color: &str) -> Result<()> {
        self.conn.execute("UPDATE profiles SET name = ?2, color = ?3 WHERE id = ?1", params![id, name, color])?;
        self.settings_changed();
        Ok(())
    }

    /// Points the profile at a new WebKit store, so the old one can be deleted as a whole.
    pub fn set_profile_store(&self, id: Id, data_store_uuid: &str) -> Result<()> {
        self.conn.execute("UPDATE profiles SET data_store_uuid = ?2 WHERE id = ?1", params![id, data_store_uuid])?;
        self.settings_changed();
        Ok(())
    }

    pub fn rename_space(&self, id: Id, name: &str) -> Result<()> {
        self.conn.execute("UPDATE spaces SET name = ?2 WHERE id = ?1", params![id, name])?;
        Ok(())
    }

    pub fn update_space(&self, id: Id, name: &str, color: &str, icon: &str) -> Result<()> {
        self.conn.execute("UPDATE spaces SET name = ?2, color = ?3, icon = ?4 WHERE id = ?1", params![id, name, color, icon])?;
        Ok(())
    }

    /// The id a shared space file carries, so a later file of the same space updates it; empty
    /// until the space is first shared or imported.
    pub fn space_share_id(&self, id: Id) -> Result<String> {
        Ok(self.conn.query_row("SELECT share_id FROM spaces WHERE id = ?1", [id], |r| r.get(0))?)
    }

    pub fn set_space_share_id(&self, id: Id, share_id: &str) -> Result<()> {
        self.conn.execute("UPDATE spaces SET share_id = ?2 WHERE id = ?1", params![id, share_id])?;
        Ok(())
    }

    /// The newest lasting space of `profile_id` that carries `share_id`.
    pub fn space_by_share_id(&self, profile_id: Id, share_id: &str) -> Result<Option<Id>> {
        if share_id.is_empty() {
            return Ok(None);
        }
        Ok(self
            .conn
            .query_row(
                "SELECT id FROM spaces WHERE profile_id = ?1 AND share_id = ?2 AND temporary = 0 ORDER BY id DESC LIMIT 1",
                params![profile_id, share_id],
                |r| r.get(0),
            )
            .optional()?)
    }

    /// A hidden space stays out of the space bar until it is shown again.
    pub fn set_space_hidden(&self, id: Id, hidden: bool) -> Result<()> {
        self.conn.execute("UPDATE spaces SET hidden = ?2 WHERE id = ?1", params![id, hidden])?;
        Ok(())
    }

    /// `theme_id` is a theme key (`browser_core::theme::ThemeRef::key`); `None` shows the theme chosen in Settings.
    pub fn set_space_theme(&self, id: Id, theme_id: Option<&str>) -> Result<()> {
        self.conn.execute("UPDATE spaces SET theme_id = ?2 WHERE id = ?1", params![id, theme_id])?;
        Ok(())
    }

    /// Leaves a space alone that has a store of its own already.
    pub fn set_space_store(&self, id: Id, data_store: &str) -> Result<()> {
        self.conn.execute("UPDATE spaces SET data_store_uuid = ?2 WHERE id = ?1 AND data_store_uuid IS NULL", params![id, data_store])?;
        Ok(())
    }

    /// Spaces that kept `data_store` for themselves, torn-off windows included, go back to their profile's.
    pub fn clear_space_store(&self, data_store: &str) -> Result<()> {
        self.conn.execute("UPDATE spaces SET data_store_uuid = NULL WHERE data_store_uuid = ?1", [data_store])?;
        Ok(())
    }

    /// Spaces that kept `data_store` for themselves, torn-off windows included, move to `fresh` together.
    pub fn renew_space_store(&self, data_store: &str, fresh: &str) -> Result<()> {
        self.conn.execute("UPDATE spaces SET data_store_uuid = ?2 WHERE data_store_uuid = ?1", [data_store, fresh])?;
        Ok(())
    }

    /// The stores the profile's spaces keep for themselves, temporary spaces included.
    pub fn space_stores(&self, profile_id: Id) -> Result<Vec<String>> {
        let mut stmt =
            self.conn.prepare("SELECT DISTINCT data_store_uuid FROM spaces WHERE profile_id = ?1 AND data_store_uuid IS NOT NULL ORDER BY data_store_uuid")?;
        let rows = stmt.query_map([profile_id], |r| r.get(0))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Spaces that showed the theme `theme_id` go back to the theme chosen in Settings.
    pub fn clear_space_theme(&self, theme_id: &str) -> Result<()> {
        self.conn.execute("UPDATE spaces SET theme_id = NULL WHERE theme_id = ?1", [theme_id])?;
        Ok(())
    }

    pub fn set_space_schedule(&self, id: Id, schedule: Schedule) -> Result<()> {
        let Schedule { days, start, end } = schedule;
        if days > 0x7f || start > 23 || end > 23 {
            return Err(Error::Invalid("schedule"));
        }
        self.conn.execute("UPDATE spaces SET schedule_days = ?2, schedule_start = ?3, schedule_end = ?4 WHERE id = ?1", params![id, days, start, end])?;
        Ok(())
    }

    /// The weekday (0 Sunday … 6 Saturday) and hour now in the Mac's time zone.
    pub fn local_time(&self) -> Result<(u8, u8)> {
        Ok(self.conn.query_row("SELECT CAST(strftime('%w', 'now', 'localtime') AS INTEGER), CAST(strftime('%H', 'now', 'localtime') AS INTEGER)", [], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })?)
    }

    pub fn rename_folder(&self, id: Id, name: &str) -> Result<()> {
        self.conn.execute("UPDATE folders SET name = ?2 WHERE id = ?1", params![id, name])?;
        Ok(())
    }

    /// Stores `icon` as given; `browser_core::icon::set_folder` checks it first.
    pub fn set_folder_icon(&self, id: Id, icon: &str) -> Result<()> {
        self.conn.execute("UPDATE folders SET icon = ?2 WHERE id = ?1", params![id, icon])?;
        Ok(())
    }

    /// Makes a folder live from `source`, already checked by `browser_core::live_folder`, or with
    /// an empty `source` stops it: its items stay as plain pinned tabs.
    pub fn set_live_source(&self, id: Id, source: &str) -> Result<()> {
        let tx = self.conn.unchecked_transaction()?;
        tx.execute(
            "UPDATE folders SET live_source = ?2, updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE id = ?1 AND live_source IS NOT ?2",
            params![id, source],
        )?;
        tx.execute("DELETE FROM live_items WHERE folder_id = ?1", [id])?;
        tx.commit()?;
        Ok(())
    }

    /// Every live folder of the profile that owns tab `tab`, with its source.
    pub fn live_sources(&self, tab: Id) -> Result<Vec<(Id, String)>> {
        let mut stmt = self.conn.prepare_cached(
            "SELECT f.id, f.live_source FROM folders f JOIN spaces s ON s.id = f.space_id
             WHERE f.live_source != '' AND s.profile_id = (SELECT s2.profile_id FROM tabs t JOIN spaces s2 ON s2.id = t.space_id WHERE t.id = ?1)",
        )?;
        let rows = stmt.query_map([tab], |r| Ok((r.get(0)?, r.get(1)?)))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Replaces a live folder's items with `items` (address, title), newest first: an item still
    /// listed keeps its tab and read state, the others are deleted, new ones come unread. An item
    /// the user moved out of the folder stays where it is and is no longer live, and an address a
    /// pinned tab of the space already holds, other than a live item, is not added again.
    /// Returns the ids of the tabs it deleted.
    pub fn replace_live_items(&self, folder: Id, items: &[(String, String)]) -> Result<Vec<Id>> {
        let tx = self.conn.unchecked_transaction()?;
        let space_id: Id = tx
            .query_row("SELECT space_id FROM folders WHERE id = ?1 AND live_source != ''", [folder], |r| r.get(0))
            .optional()?
            .ok_or(Error::Invalid("live folder"))?;
        tx.execute("DELETE FROM live_items WHERE folder_id = ?1 AND tab_id NOT IN (SELECT id FROM tabs WHERE folder_id = ?1)", [folder])?;
        let kept: Vec<(Id, String)> = {
            let mut stmt = tx.prepare("SELECT t.id, COALESCE(t.pinned_url, t.url) FROM live_items l JOIN tabs t ON t.id = l.tab_id WHERE l.folder_id = ?1")?;
            let rows = stmt.query_map([folder], |r| Ok((r.get(0)?, r.get(1)?)))?;
            rows.collect::<rusqlite::Result<_>>()?
        };
        let mut deleted = Vec::new();
        for (id, url) in &kept {
            if !items.iter().any(|(u, _)| u == url) {
                tx.execute("DELETE FROM tabs WHERE id = ?1", [id])?;
                deleted.push(*id);
            }
        }
        let mut order = Vec::with_capacity(items.len());
        for (url, title) in items {
            let elsewhere: bool = tx.query_row(
                "SELECT EXISTS (SELECT 1 FROM tabs WHERE space_id = ?1 AND kind != 'ephemeral' AND COALESCE(pinned_url, url) = ?2
                                AND NOT EXISTS (SELECT 1 FROM live_items l WHERE l.tab_id = tabs.id AND l.folder_id IS tabs.folder_id))",
                params![space_id, url],
                |r| r.get(0),
            )?;
            match kept.iter().find(|(_, u)| u == url) {
                None if elsewhere => {}
                Some((id, _)) => {
                    tx.execute("UPDATE tabs SET title = ?2 WHERE id = ?1", params![id, title])?;
                    order.push(*id);
                }
                None => {
                    tx.execute(
                        "INSERT INTO tabs (space_id, folder_id, kind, url, title, position, pinned_url) VALUES (?1, ?2, 'pinned', ?3, ?4, 0, ?3)",
                        params![space_id, folder, url, title],
                    )?;
                    let id = tx.last_insert_rowid();
                    tx.execute("INSERT INTO live_items (tab_id, folder_id) VALUES (?1, ?2)", params![id, folder])?;
                    order.push(id);
                }
            }
        }
        let others: Vec<Id> = {
            let mut stmt = tx.prepare(
                "SELECT id FROM tabs WHERE folder_id = ?1 AND kind = 'pinned' AND id NOT IN (SELECT tab_id FROM live_items WHERE folder_id = ?1) ORDER BY position",
            )?;
            let rows = stmt.query_map([folder], |r| r.get(0))?;
            rows.collect::<rusqlite::Result<_>>()?
        };
        for (pos, id) in (0i64..).zip(order.iter().chain(&others)) {
            tx.execute("UPDATE tabs SET position = ?2 WHERE id = ?1", params![id, pos])?;
        }
        tx.commit()?;
        Ok(deleted)
    }

    /// The live items of a space the user has not opened yet.
    pub fn unread_live_items(&self, space_id: Id) -> Result<HashSet<Id>> {
        let mut stmt = self.conn.prepare_cached(
            "SELECT l.tab_id FROM live_items l JOIN tabs t ON t.id = l.tab_id AND t.folder_id = l.folder_id WHERE t.space_id = ?1 AND l.unread = 1",
        )?;
        let rows = stmt.query_map([space_id], |r| r.get(0))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn mark_live_read(&self, tab: Id) -> Result<()> {
        self.conn.execute("UPDATE live_items SET unread = 0 WHERE tab_id = ?1", [tab])?;
        Ok(())
    }

    pub fn create_group(&self, space_id: Id, name: &str) -> Result<Group> {
        self.conn.execute(
            "INSERT INTO groups (space_id, name, position)
             VALUES (?1, ?2, (SELECT COALESCE(MAX(position) + 1, 0) FROM groups WHERE space_id = ?1))",
            params![space_id, name],
        )?;
        Ok(self.conn.query_row(
            "SELECT id, space_id, name, position, collapsed, color, icon FROM groups WHERE id = ?1",
            [self.conn.last_insert_rowid()],
            group_row,
        )?)
    }

    pub fn groups(&self, space_id: Id) -> Result<Vec<Group>> {
        let mut stmt = self.conn.prepare("SELECT id, space_id, name, position, collapsed, color, icon FROM groups WHERE space_id = ?1 ORDER BY position")?;
        let rows = stmt.query_map([space_id], group_row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn update_group(&self, id: Id, name: &str, collapsed: bool) -> Result<()> {
        self.conn.execute("UPDATE groups SET name = ?2, collapsed = ?3 WHERE id = ?1", params![id, name, collapsed])?;
        Ok(())
    }

    pub fn set_group_color(&self, id: Id, color: &str) -> Result<()> {
        self.conn.execute("UPDATE groups SET color = ?2 WHERE id = ?1", params![id, color])?;
        Ok(())
    }

    /// Stores `icon` as given; `browser_core::icon::set_group` checks it first.
    pub fn set_group_icon(&self, id: Id, icon: &str) -> Result<()> {
        self.conn.execute("UPDATE groups SET icon = ?2 WHERE id = ?1", params![id, icon])?;
        Ok(())
    }

    /// Moves a group to `index` among the groups of its space.
    pub fn move_group(&self, id: Id, index: usize) -> Result<()> {
        let tx = self.conn.unchecked_transaction()?;
        let space_id: Id = tx.query_row("SELECT space_id FROM groups WHERE id = ?1", [id], |r| r.get(0))?;
        let mut ids: Vec<Id> = {
            let mut stmt = tx.prepare("SELECT id FROM groups WHERE space_id = ?1 AND id != ?2 ORDER BY position")?;
            stmt.query_map(params![space_id, id], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?
        };
        ids.insert(index.min(ids.len()), id);
        for (pos, group_id) in ids.iter().enumerate() {
            tx.execute("UPDATE groups SET position = ?2 WHERE id = ?1", params![group_id, pos as i64])?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Deletes the group and, through the cascade, every tab in it.
    pub fn delete_group(&self, id: Id) -> Result<()> {
        self.conn.execute("DELETE FROM groups WHERE id = ?1", [id])?;
        Ok(())
    }

    /// Deletes the group and keeps its tabs, ungrouped.
    pub fn ungroup(&self, id: Id) -> Result<()> {
        let tx = self.conn.unchecked_transaction()?;
        tx.execute("UPDATE tabs SET group_id = NULL WHERE group_id = ?1", [id])?;
        tx.execute("DELETE FROM groups WHERE id = ?1", [id])?;
        tx.commit()?;
        Ok(())
    }

    /// Puts an unpinned tab into a group of its own space, or takes it out with `None`.
    pub fn set_tab_group(&self, id: Id, group_id: Option<Id>) -> Result<()> {
        let changed = self.conn.execute(
            "UPDATE tabs SET group_id = ?2 WHERE id = ?1 AND kind = 'ephemeral'
             AND (?2 IS NULL OR space_id = (SELECT space_id FROM groups WHERE id = ?2))",
            params![id, group_id],
        )?;
        if changed == 0 {
            return Err(Error::Invalid("tab group"));
        }
        Ok(())
    }

    /// Applies `layout` to the space's top-level unpinned tabs and its groups in one transaction;
    /// the ids of the groups it created. Tabs and groups gone since the layout was made are skipped,
    /// ones of another space refuse the whole layout, and unlisted ones keep their order after the
    /// listed ones. A tab only moves into a group while loose, or out of one, never from one group
    /// into another, so a layout made from an older view of the space cannot regroup it. A
    /// collapsed group that receives a tab is expanded.
    pub fn apply_layout(&self, space_id: Id, layout: &Layout) -> Result<Vec<Id>> {
        let tx = self.conn.unchecked_transaction()?;
        let mut created = Vec::with_capacity(layout.new_groups.len());
        for (name, color, icon) in &layout.new_groups {
            let group = self.create_group(space_id, name)?;
            self.set_group_color(group.id, color)?;
            self.set_group_icon(group.id, icon)?;
            created.push(group.id);
        }
        let ids = |sql: &str| -> Result<Vec<Id>> {
            let mut stmt = tx.prepare(sql)?;
            let rows = stmt.query_map([space_id], |r| r.get(0))?;
            Ok(rows.collect::<rusqlite::Result<_>>()?)
        };
        let zone = ids("SELECT id FROM tabs WHERE space_id = ?1 AND kind = 'ephemeral' AND folder_id IS NULL ORDER BY position")?;
        let groups = ids("SELECT id FROM groups WHERE space_id = ?1 ORDER BY position")?;
        let in_zone: HashSet<Id> = zone.iter().copied().collect();
        let space_of = |table: &str, id: Id| -> Result<Option<Id>> {
            Ok(tx.query_row(&format!("SELECT space_id FROM {table} WHERE id = ?1"), [id], |r| r.get(0)).optional()?)
        };
        let group = |slot: Slot| -> Result<Option<Option<Id>>> {
            match slot {
                Slot::Loose => Ok(Some(None)),
                Slot::New(i) => created.get(i).map(|&id| Some(Some(id))).ok_or(Error::Invalid("layout group")),
                Slot::Group(id) => match space_of("groups", id)? {
                    Some(space) if space == space_id => Ok(Some(Some(id))),
                    Some(_) => Err(Error::Invalid("layout group")),
                    None => Ok(None),
                },
            }
        };
        let (mut order, mut placed) = (Vec::with_capacity(zone.len()), HashSet::new());
        for &(id, slot) in &layout.tabs {
            if !in_zone.contains(&id) || placed.contains(&id) {
                if space_of("tabs", id)?.is_some_and(|space| space != space_id) {
                    return Err(Error::Invalid("layout tab"));
                }
                continue;
            }
            let Some(group_id) = group(slot)? else { continue };
            let moved =
                tx.execute("UPDATE tabs SET group_id = ?2 WHERE id = ?1 AND group_id IS NOT ?2 AND (group_id IS NULL OR ?2 IS NULL)", params![id, group_id])?;
            if moved > 0 && group_id.is_some() {
                tx.execute("UPDATE groups SET collapsed = 0 WHERE id = ?1", [group_id])?;
            } else if moved == 0 && tx.query_row("SELECT group_id FROM tabs WHERE id = ?1", [id], |r| r.get::<_, Option<Id>>(0))? != group_id {
                continue;
            }
            placed.insert(id);
            order.push(id);
        }
        order.extend(zone.iter().filter(|id| !placed.contains(id)));
        let (mut group_order, mut listed) = (Vec::with_capacity(groups.len() + created.len()), HashSet::new());
        for &slot in &layout.groups {
            match group(slot)? {
                Some(Some(id)) if listed.insert(id) => group_order.push(id),
                Some(None) => return Err(Error::Invalid("layout group")),
                _ => {}
            }
        }
        group_order.extend(groups.iter().filter(|id| !listed.contains(id)));
        for &id in &layout.drop_if_empty {
            tx.execute("DELETE FROM groups WHERE id = ?1 AND space_id = ?2 AND NOT EXISTS (SELECT 1 FROM tabs WHERE group_id = ?1)", params![id, space_id])?;
        }
        for &id in &layout.collapse {
            tx.execute("UPDATE groups SET collapsed = 1 WHERE id = ?1 AND space_id = ?2", params![id, space_id])?;
        }
        for (table, ids) in [("tabs", &order), ("groups", &group_order)] {
            let mut renumber = tx.prepare(&format!("UPDATE {table} SET position = ?2 WHERE id = ?1"))?;
            for (pos, id) in ids.iter().enumerate() {
                renumber.execute(params![id, pos as i64])?;
            }
        }
        tx.commit()?;
        Ok(created)
    }

    /// Adds a bookmark, or a bookmark folder when `url` is `None`, at the end of `parent_id`.
    pub fn add_bookmark(&self, profile_id: Id, parent_id: Option<Id>, url: Option<&str>, title: &str, at: i64) -> Result<Bookmark> {
        self.conn.execute(
            "INSERT INTO bookmarks (profile_id, parent_id, url, title, position, created_at)
             SELECT ?1, ?2, ?3, ?4, (SELECT COALESCE(MAX(position) + 1, 0) FROM bookmarks WHERE profile_id = ?1 AND parent_id IS ?2), ?5
             WHERE ?2 IS NULL OR EXISTS (SELECT 1 FROM bookmarks WHERE id = ?2 AND profile_id = ?1 AND url IS NULL)",
            params![profile_id, parent_id, url, title, at],
        )?;
        if self.conn.changes() == 0 {
            return Err(Error::Invalid("bookmark folder"));
        }
        Ok(self.conn.query_row(
            "SELECT id, profile_id, parent_id, url, title, position, created_at FROM bookmarks WHERE id = ?1",
            [self.conn.last_insert_rowid()],
            bookmark_row,
        )?)
    }

    /// Every bookmark and bookmark folder of a profile, ordered by parent and position.
    pub fn bookmarks(&self, profile_id: Id) -> Result<Vec<Bookmark>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, profile_id, parent_id, url, title, position, created_at FROM bookmarks
             WHERE profile_id = ?1 ORDER BY parent_id, position, id",
        )?;
        let rows = stmt.query_map([profile_id], bookmark_row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// The profile's bookmark count, and a pair that changes with every write to the database from
    /// this connection or another.
    pub fn bookmarks_signature(&self, profile_id: Id) -> Result<(i64, (i64, i64))> {
        Ok(self.conn.query_row(
            "SELECT COUNT(*), total_changes(), (SELECT data_version FROM pragma_data_version) FROM bookmarks WHERE profile_id = ?1",
            [profile_id],
            |r| Ok((r.get(0)?, (r.get(1)?, r.get(2)?))),
        )?)
    }

    pub fn rename_bookmark(&self, id: Id, title: &str) -> Result<()> {
        self.conn.execute("UPDATE bookmarks SET title = ?2 WHERE id = ?1", params![id, title])?;
        Ok(())
    }

    /// Moves a bookmark or folder to the end of `parent_id`, a folder of the same profile outside it.
    pub fn move_bookmark(&self, id: Id, parent_id: Option<Id>) -> Result<()> {
        let changed = self.conn.execute(
            "UPDATE bookmarks SET parent_id = ?2,
                 position = (SELECT COALESCE(MAX(b.position) + 1, 0) FROM bookmarks b WHERE b.profile_id = bookmarks.profile_id AND b.parent_id IS ?2)
             WHERE id = ?1 AND (?2 IS NULL OR (
                 EXISTS (SELECT 1 FROM bookmarks f WHERE f.id = ?2 AND f.url IS NULL AND f.profile_id = bookmarks.profile_id)
                 AND ?2 NOT IN (WITH RECURSIVE inside(id) AS (SELECT ?1 UNION ALL SELECT b.id FROM bookmarks b JOIN inside ON b.parent_id = inside.id)
                                SELECT id FROM inside)))",
            params![id, parent_id],
        )?;
        if changed == 0 {
            return Err(Error::Invalid("bookmark folder"));
        }
        Ok(())
    }

    pub fn place_bookmark(&self, id: Id, parent_id: Option<Id>, before: Option<Id>) -> Result<()> {
        let tx = self.conn.unchecked_transaction()?;
        self.move_bookmark(id, parent_id)?;
        let mut order: Vec<Id> = tx
            .prepare(
                "SELECT b.id FROM bookmarks b JOIN bookmarks m ON m.id = ?1
                 WHERE b.profile_id = m.profile_id AND b.parent_id IS ?2 AND b.id != ?1 ORDER BY b.position, b.id",
            )?
            .query_map(params![id, parent_id], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        order.insert(before.and_then(|b| order.iter().position(|o| *o == b)).unwrap_or(order.len()), id);
        {
            let mut renumber = tx.prepare("UPDATE bookmarks SET position = ?2 WHERE id = ?1 AND position IS NOT ?2")?;
            for (pos, id) in order.iter().enumerate() {
                renumber.execute(params![id, pos as i64])?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    pub fn delete_bookmark(&self, id: Id) -> Result<()> {
        self.conn.execute("DELETE FROM bookmarks WHERE id = ?1", [id])?;
        Ok(())
    }

    pub fn create_snapshot(&self, profile_id: Id, name: &str, at: i64, data: &[u8]) -> Result<Snapshot> {
        self.conn.execute("INSERT INTO snapshots (profile_id, name, created_at, data) VALUES (?1, ?2, ?3, ?4)", params![profile_id, name, at, data])?;
        Ok(Snapshot { id: self.conn.last_insert_rowid(), profile_id, name: name.to_owned(), created_at: at })
    }

    /// Newest first, without their data.
    pub fn snapshots(&self, profile_id: Id) -> Result<Vec<Snapshot>> {
        let mut stmt = self.conn.prepare("SELECT id, profile_id, name, created_at FROM snapshots WHERE profile_id = ?1 ORDER BY created_at DESC, id DESC")?;
        let rows = stmt.query_map([profile_id], |r| Ok(Snapshot { id: r.get(0)?, profile_id: r.get(1)?, name: r.get(2)?, created_at: r.get(3)? }))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn snapshot_data(&self, profile_id: Id, id: Id) -> Result<Vec<u8>> {
        Ok(self.conn.query_row("SELECT data FROM snapshots WHERE profile_id = ?1 AND id = ?2", params![profile_id, id], |r| r.get(0))?)
    }

    pub fn rename_snapshot(&self, profile_id: Id, id: Id, name: &str) -> Result<()> {
        self.conn.execute("UPDATE snapshots SET name = ?3 WHERE profile_id = ?1 AND id = ?2", params![profile_id, id, name])?;
        Ok(())
    }

    pub fn ai_commands(&self, profile_id: Id) -> Result<Vec<AiCommand>> {
        let mut stmt = self.conn.prepare("SELECT id, profile_id, name, template FROM ai_commands WHERE profile_id = ?1 ORDER BY id")?;
        let rows = stmt.query_map([profile_id], |r| Ok(AiCommand { id: r.get(0)?, profile_id: r.get(1)?, name: r.get(2)?, template: r.get(3)? }))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// A blank name, one over `MAX_AI_NAME` bytes or with control or invisible characters, or a
    /// template over `MAX_AI_TEMPLATE` bytes is refused; the template is saved `visible`.
    pub fn create_ai_command(&self, profile_id: Id, name: &str, template: &str) -> Result<AiCommand> {
        let template = check_ai_command(name, template)?;
        self.conn.execute("INSERT INTO ai_commands (profile_id, name, template) VALUES (?1, ?2, ?3)", params![profile_id, name, template])?;
        Ok(AiCommand { id: self.conn.last_insert_rowid(), profile_id, name: name.to_owned(), template })
    }

    pub fn update_ai_command(&self, profile_id: Id, id: Id, name: &str, template: &str) -> Result<()> {
        let template = check_ai_command(name, template)?;
        self.conn.execute("UPDATE ai_commands SET name = ?3, template = ?4 WHERE profile_id = ?1 AND id = ?2", params![profile_id, id, name, template])?;
        Ok(())
    }

    pub fn delete_ai_command(&self, profile_id: Id, id: Id) -> Result<()> {
        self.conn.execute("DELETE FROM ai_commands WHERE profile_id = ?1 AND id = ?2", params![profile_id, id])?;
        self.checkpoint().ok();
        Ok(())
    }

    pub fn snippets(&self, profile_id: Id) -> Result<Vec<Snippet>> {
        let mut stmt = self.conn.prepare("SELECT id, profile_id, name, body FROM snippets WHERE profile_id = ?1 ORDER BY name")?;
        let rows = stmt.query_map([profile_id], |r| Ok(Snippet { id: r.get(0)?, profile_id: r.get(1)?, name: r.get(2)?, body: r.get(3)? }))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Saves `body`, `visible`, under `name`, replacing the profile's snippet of that name.
    /// Refused for a private profile, an invalid name (`valid_snippet_name`), an empty body or one
    /// over `MAX_SNIPPET` bytes.
    pub fn save_snippet(&self, profile_id: Id, name: &str, body: &str) -> Result<Snippet> {
        let body = visible(body);
        if !valid_snippet_name(name) || body.trim().is_empty() || body.len() > MAX_SNIPPET {
            return Err(Error::Invalid("snippet"));
        }
        let id = match self.conn.query_row(
            "INSERT INTO snippets (profile_id, name, body) SELECT id, ?2, ?3 FROM profiles WHERE id = ?1 AND NOT is_private
             ON CONFLICT (profile_id, name) DO UPDATE SET body = ?3 RETURNING id",
            params![profile_id, name, body],
            |r| r.get(0),
        ) {
            Err(rusqlite::Error::QueryReturnedNoRows) => return Err(Error::Invalid("snippet")),
            other => other?,
        };
        Ok(Snippet { id, profile_id, name: name.to_owned(), body })
    }

    pub fn delete_snippet(&self, profile_id: Id, id: Id) -> Result<()> {
        self.conn.execute("DELETE FROM snippets WHERE profile_id = ?1 AND id = ?2", params![profile_id, id])?;
        self.checkpoint().ok();
        Ok(())
    }

    pub fn quick_links(&self, profile_id: Id) -> Result<Option<Vec<(String, String)>>> {
        let links: Option<String> = self.conn.query_row("SELECT links FROM quick_links WHERE profile_id = ?1", [profile_id], |r| r.get(0)).optional()?;
        links.map(|links| serde_json::from_str(&links).map_err(|_| Error::Invalid("quick links"))).transpose()
    }

    pub fn set_quick_links(&self, profile_id: Id, links: &[(String, String)]) -> Result<()> {
        if links.len() > MAX_QUICK_LINKS {
            return Err(Error::Invalid("quick links"));
        }
        let links: Vec<(String, String)> = links.iter().map(|(title, url)| (visible(title), visible(url))).collect();
        let saved = self.conn.execute(
            "INSERT INTO quick_links (profile_id, links) SELECT id, ?2 FROM profiles WHERE id = ?1 AND NOT is_private
             ON CONFLICT (profile_id) DO UPDATE SET links = ?2",
            params![profile_id, serde_json::to_string(&links).map_err(|_| Error::Invalid("quick links"))?],
        )?;
        if saved == 0 { Err(Error::Invalid("quick links")) } else { Ok(()) }
    }

    pub fn notes(&self, profile_id: Id) -> Result<Vec<Note>> {
        let mut stmt = self.conn.prepare("SELECT id, profile_id, title, body, updated FROM notes WHERE profile_id = ?1 ORDER BY updated DESC, id DESC")?;
        let rows =
            stmt.query_map([profile_id], |r| Ok(Note { id: r.get(0)?, profile_id: r.get(1)?, title: r.get(2)?, body: r.get(3)?, updated: r.get(4)? }))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Adds a note (`id` none) or replaces the profile's note `id`, `visible` and with the title on
    /// one line. Refused for a private profile, for an empty
    /// note, a title past `MAX_NOTE_TITLE` characters, text past `MAX_NOTE` bytes, or for a new note past `MAX_NOTES`.
    pub fn save_note(&self, profile_id: Id, id: Option<Id>, title: &str, body: &str) -> Result<Note> {
        let title = visible(title).split_whitespace().collect::<Vec<_>>().join(" ");
        let body = visible(body);
        if (title.is_empty() && body.trim().is_empty()) || title.chars().count() > MAX_NOTE_TITLE || body.len() > MAX_NOTE {
            return Err(Error::Invalid("note"));
        }
        let updated = now_ms();
        let id = match id {
            None => self.conn.query_row(
                "INSERT INTO notes (profile_id, title, body, updated)
                 SELECT id, ?2, ?3, ?4 FROM profiles
                 WHERE id = ?1 AND NOT is_private AND (SELECT COUNT(*) FROM notes WHERE profile_id = ?1) < ?5
                 RETURNING id",
                params![profile_id, title, body, updated, MAX_NOTES as i64],
                |r| r.get(0),
            ),
            Some(id) => self.conn.query_row(
                "UPDATE notes SET title = ?3, body = ?4, updated = ?5
                 WHERE id = ?2 AND profile_id = ?1 AND profile_id IN (SELECT id FROM profiles WHERE NOT is_private)
                 RETURNING id",
                params![profile_id, id, title, body, updated],
                |r| r.get(0),
            ),
        };
        let id = match id {
            Err(rusqlite::Error::QueryReturnedNoRows) => return Err(Error::Invalid("note")),
            other => other?,
        };
        Ok(Note { id, profile_id, title, body, updated })
    }

    pub fn easels(&self, profile_id: Id) -> Result<Vec<Easel>> {
        let mut stmt = self.conn.prepare("SELECT id, profile_id, title, updated FROM easels WHERE profile_id = ?1 ORDER BY updated DESC, id DESC")?;
        let rows = stmt.query_map([profile_id], |r| Ok(Easel { id: r.get(0)?, profile_id: r.get(1)?, title: r.get(2)?, updated: r.get(3)? }))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Adds an easel (`id` none) or renames the profile's easel `id`, its title `visible` on one
    /// line. Refused for a private profile, an empty title or one past `MAX_EASEL_TITLE`
    /// characters, and for a new easel past `MAX_EASELS`.
    pub fn save_easel(&self, profile_id: Id, id: Option<Id>, title: &str) -> Result<Easel> {
        let title = visible(title).split_whitespace().collect::<Vec<_>>().join(" ");
        if title.is_empty() || title.chars().count() > MAX_EASEL_TITLE {
            return Err(Error::Invalid("easel"));
        }
        let updated = now_ms();
        let id = match id {
            None => self.conn.query_row(
                "INSERT INTO easels (profile_id, title, updated)
                 SELECT id, ?2, ?3 FROM profiles
                 WHERE id = ?1 AND NOT is_private AND (SELECT COUNT(*) FROM easels WHERE profile_id = ?1) < ?4
                 RETURNING id",
                params![profile_id, title, updated, MAX_EASELS as i64],
                |r| r.get(0),
            ),
            Some(id) => self.conn.query_row(
                "UPDATE easels SET title = ?3, updated = ?4
                 WHERE id = ?2 AND profile_id = ?1 AND profile_id IN (SELECT id FROM profiles WHERE NOT is_private)
                 RETURNING id",
                params![profile_id, id, title, updated],
                |r| r.get(0),
            ),
        };
        let id = match id {
            Err(rusqlite::Error::QueryReturnedNoRows) => return Err(Error::Invalid("easel")),
            other => other?,
        };
        Ok(Easel { id, profile_id, title, updated })
    }

    pub fn delete_easel(&self, profile_id: Id, id: Id) -> Result<()> {
        self.conn.execute("DELETE FROM easels WHERE profile_id = ?1 AND id = ?2", params![profile_id, id])?;
        self.checkpoint().ok();
        Ok(())
    }

    /// The items of the profile's easel `easel_id`, without their pictures (`easel_image`).
    pub fn easel_items(&self, profile_id: Id, easel_id: Id) -> Result<Vec<EaselItem>> {
        let mut stmt = self.conn.prepare(
            "SELECT i.id, i.easel_id, i.kind, i.x, i.y, i.w, i.h, i.text, i.url FROM easel_items i JOIN easels e ON e.id = i.easel_id
             WHERE e.profile_id = ?1 AND i.easel_id = ?2 ORDER BY i.id",
        )?;
        let rows = stmt.query_map(params![profile_id, easel_id], |r| {
            let (kind, live) = match r.get::<_, String>(2)?.as_str() {
                "note" => (EaselItemKind::Note, false),
                "clip" => (EaselItemKind::Clip, false),
                "live" => (EaselItemKind::Clip, true),
                _ => return Err(invalid(2)),
            };
            Ok(EaselItem {
                id: r.get(0)?,
                easel_id: r.get(1)?,
                kind,
                live,
                frame: (r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?),
                text: r.get(7)?,
                url: r.get(8)?,
                image: None,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// The picture of the profile's clip `id`.
    pub fn easel_image(&self, profile_id: Id, id: Id) -> Result<Option<Vec<u8>>> {
        let image = self
            .conn
            .query_row(
                "SELECT image FROM easel_items WHERE id = ?2 AND easel_id IN (SELECT id FROM easels WHERE profile_id = ?1)",
                params![profile_id, id],
                |r| r.get::<_, Option<Vec<u8>>>(0),
            )
            .optional()?;
        Ok(image.flatten())
    }

    /// Adds `item` to the profile's easel `easel_id`, its text `visible`. A note needs text; a clip
    /// needs a PNG of at most `MAX_CLIP` bytes and the http(s) address it came from, and starts
    /// not live (`set_easel_live`). Refused for a private profile, a frame outside `EASEL_CANVAS`
    /// and past `MAX_EASEL_ITEMS`.
    pub fn add_easel_item(&self, profile_id: Id, easel_id: Id, item: &EaselItem) -> Result<Id> {
        let text = visible(&item.text);
        let fits = !item.live
            && match item.kind {
                EaselItemKind::Note => !text.trim().is_empty() && item.image.is_none() && item.url.is_empty(),
                EaselItemKind::Clip => clip_png(item.image.as_deref()) && clip_url(&item.url),
            };
        if !fits || text.len() > MAX_EASEL_TEXT || !easel_frame(item.frame) {
            return Err(Error::Invalid("easel item"));
        }
        let kind = if item.kind == EaselItemKind::Note { "note" } else { "clip" };
        let (x, y, w, h) = item.frame;
        let id = self.conn.query_row(
            "INSERT INTO easel_items (easel_id, kind, x, y, w, h, text, url, image)
             SELECT e.id, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10 FROM easels e JOIN profiles p ON p.id = e.profile_id
             WHERE e.id = ?2 AND e.profile_id = ?1 AND NOT p.is_private AND (SELECT COUNT(*) FROM easel_items WHERE easel_id = ?2) < ?11
             RETURNING id",
            params![profile_id, easel_id, kind, x, y, w, h, text, item.url, item.image, MAX_EASEL_ITEMS as i64],
            |r| r.get(0),
        );
        let id = match id {
            Err(rusqlite::Error::QueryReturnedNoRows) => return Err(Error::Invalid("easel item")),
            other => other?,
        };
        self.touch_easel(easel_id);
        Ok(id)
    }

    /// Makes the profile's clip `id` live, or a plain clip again; refused once its easel has
    /// `MAX_LIVE_CLIPS` live clips.
    pub fn set_easel_live(&self, profile_id: Id, id: Id, live: bool) -> Result<()> {
        let changed = self.conn.execute(
            "UPDATE easel_items SET kind = CASE WHEN ?3 THEN 'live' ELSE 'clip' END
             WHERE id = ?2 AND kind IN ('clip', 'live') AND easel_id IN (SELECT id FROM easels WHERE profile_id = ?1)
               AND (NOT ?3 OR kind = 'live' OR (SELECT COUNT(*) FROM easel_items l WHERE l.easel_id = easel_items.easel_id AND l.kind = 'live') < ?4)",
            params![profile_id, id, live, MAX_LIVE_CLIPS as i64],
        )?;
        if changed == 0 {
            return Err(Error::Invalid("easel item"));
        }
        Ok(())
    }

    /// Replaces the picture of the profile's live clip `id` with `png`, a PNG of at most `MAX_CLIP`
    /// bytes.
    pub fn refresh_easel_clip(&self, profile_id: Id, id: Id, png: &[u8]) -> Result<()> {
        if !clip_png(Some(png)) {
            return Err(Error::Invalid("easel item"));
        }
        let changed = self.conn.execute(
            "UPDATE easel_items SET image = ?3 WHERE id = ?2 AND kind = 'live' AND easel_id IN (SELECT id FROM easels WHERE profile_id = ?1)",
            params![profile_id, id, png],
        )?;
        if changed == 0 {
            return Err(Error::Invalid("easel item"));
        }
        Ok(())
    }

    /// Moves or resizes the profile's easel item `id` to `frame`, inside `EASEL_CANVAS`.
    pub fn move_easel_item(&self, profile_id: Id, id: Id, frame: (f32, f32, f32, f32)) -> Result<()> {
        if !easel_frame(frame) {
            return Err(Error::Invalid("easel item"));
        }
        let (x, y, w, h) = frame;
        let easel: Option<Id> = self
            .conn
            .query_row(
                "UPDATE easel_items SET x = ?3, y = ?4, w = ?5, h = ?6
                 WHERE id = ?2 AND easel_id IN (SELECT id FROM easels WHERE profile_id = ?1)
                 RETURNING easel_id",
                params![profile_id, id, x, y, w, h],
                |r| r.get(0),
            )
            .optional()?;
        easel.map(|e| self.touch_easel(e)).ok_or(Error::Invalid("easel item"))
    }

    pub fn delete_easel_item(&self, profile_id: Id, id: Id) -> Result<()> {
        self.conn.execute("DELETE FROM easel_items WHERE id = ?2 AND easel_id IN (SELECT id FROM easels WHERE profile_id = ?1)", params![profile_id, id])?;
        self.checkpoint().ok();
        Ok(())
    }

    fn touch_easel(&self, id: Id) {
        self.conn.execute("UPDATE easels SET updated = ?2 WHERE id = ?1", params![id, now_ms()]).ok();
    }

    pub fn delete_note(&self, profile_id: Id, id: Id) -> Result<()> {
        self.conn.execute("DELETE FROM notes WHERE profile_id = ?1 AND id = ?2", params![profile_id, id])?;
        self.checkpoint().ok();
        Ok(())
    }

    /// The profile's chats without their turns, last changed first.
    pub fn chat_titles(&self, profile_id: Id) -> Result<Vec<ChatTitle>> {
        let mut stmt = self.conn.prepare("SELECT id, title, updated FROM chats WHERE profile_id = ?1 ORDER BY updated DESC, id DESC")?;
        let rows = stmt.query_map([profile_id], |r| Ok(ChatTitle { id: r.get(0)?, title: r.get(1)?, updated: r.get(2)? }))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// The profile's chat `id`; none when it has no such chat or its rows cannot be read.
    pub fn chat(&self, profile_id: Id, id: Id) -> Result<Option<Chat>> {
        let row = self.conn.query_row("SELECT title, turns, sources, updated FROM chats WHERE profile_id = ?1 AND id = ?2", params![profile_id, id], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?, r.get::<_, i64>(3)?))
        });
        let (title, turns, sources, updated) = match row {
            Err(rusqlite::Error::QueryReturnedNoRows) => return Ok(None),
            other => other?,
        };
        let (Some(turns), Some(sources)) = (chat_turns(&turns), chat_sources(&sources)) else { return Ok(None) };
        Ok(Some(Chat { id, profile_id, title, turns, sources, updated }))
    }

    /// Adds a chat (`id` none) or replaces the profile's chat `id`, its title `visible` on one
    /// line (`None` keeps a saved chat's title) and its text `visible`. Refused for a private
    /// profile, an empty chat, a new chat without a title, a title past `MAX_NOTE_TITLE`
    /// characters, turns and sources past `MAX_CHAT` bytes, or a new chat past `MAX_CHATS`.
    pub fn save_chat(&self, profile_id: Id, id: Option<Id>, title: Option<&str>, turns: &[ChatTurn], sources: &[(String, usize)]) -> Result<Id> {
        use serde_json::json;
        let title = title.map(|t| visible(t).split_whitespace().collect::<Vec<_>>().join(" "));
        let turns_json = serde_json::Value::Array(
            turns.iter().map(|t| json!({ "you": t.you, "text": visible(&t.text), "by": t.by.as_deref().map(visible), "interrupted": t.interrupted, "command": t.command })).collect(),
        )
        .to_string();
        let sources_json = serde_json::Value::Array(sources.iter().map(|(url, since)| json!([visible(url), since])).collect()).to_string();
        let bad_title = title.as_ref().map_or(id.is_none(), |t| t.is_empty() || t.chars().count() > MAX_NOTE_TITLE);
        if turns.is_empty() || bad_title || turns_json.len() + sources_json.len() > MAX_CHAT {
            return Err(Error::Invalid("chat"));
        }
        let updated = now_ms();
        let id = match id {
            None => self.conn.query_row(
                "INSERT INTO chats (profile_id, title, turns, sources, updated)
                 SELECT id, ?2, ?3, ?4, ?5 FROM profiles
                 WHERE id = ?1 AND NOT is_private AND (SELECT COUNT(*) FROM chats WHERE profile_id = ?1) < ?6
                 RETURNING id",
                params![profile_id, title, turns_json, sources_json, updated, MAX_CHATS as i64],
                |r| r.get(0),
            ),
            Some(id) => self.conn.query_row(
                "UPDATE chats SET title = COALESCE(?3, title), turns = ?4, sources = ?5, updated = ?6
                 WHERE id = ?2 AND profile_id = ?1 AND profile_id IN (SELECT id FROM profiles WHERE NOT is_private)
                 RETURNING id",
                params![profile_id, id, title, turns_json, sources_json, updated],
                |r| r.get(0),
            ),
        };
        self.chats_changed();
        match id {
            Err(rusqlite::Error::QueryReturnedNoRows) => Err(Error::Invalid("chat")),
            other => Ok(other?),
        }
    }

    /// Renames the profile's chat `id`, with the rules of `save_chat`'s title.
    pub fn rename_chat(&self, profile_id: Id, id: Id, title: &str) -> Result<()> {
        let title = visible(title).split_whitespace().collect::<Vec<_>>().join(" ");
        if title.is_empty() || title.chars().count() > MAX_NOTE_TITLE {
            return Err(Error::Invalid("chat title"));
        }
        self.chats_changed();
        match self.conn.execute("UPDATE chats SET title = ?3 WHERE profile_id = ?1 AND id = ?2", params![profile_id, id, title])? {
            0 => Err(Error::Invalid(MISSING_CHAT)),
            _ => Ok(()),
        }
    }

    pub fn delete_chat(&self, profile_id: Id, id: Id) -> Result<()> {
        self.conn.execute("DELETE FROM chats WHERE profile_id = ?1 AND id = ?2", params![profile_id, id])?;
        self.chats_changed();
        self.checkpoint().ok();
        Ok(())
    }

    pub fn delete_chats(&self, profile_id: Id) -> Result<()> {
        self.conn.execute("DELETE FROM chats WHERE profile_id = ?1", [profile_id])?;
        self.chats_changed();
        self.checkpoint().ok();
        Ok(())
    }

    /// When the profile was created, when it last showed any feature hint, and how often it
    /// showed `hint`.
    pub fn hint_counts(&self, profile_id: Id, hint: &str) -> Result<(i64, Option<i64>, i64)> {
        Ok(self.conn.query_row(
            "SELECT created_at, (SELECT MAX(last_at) FROM feature_hints WHERE profile_id = ?1),
                    COALESCE((SELECT shown FROM feature_hints WHERE profile_id = ?1 AND hint = ?2), 0)
             FROM profiles WHERE id = ?1",
            params![profile_id, hint],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )?)
    }

    /// Counts a shown hint; refused for a private profile.
    pub fn count_hint(&self, profile_id: Id, hint: &str, now: i64) -> Result<()> {
        let counted = self.conn.execute(
            "INSERT INTO feature_hints (profile_id, hint, shown, last_at) SELECT id, ?2, 1, ?3 FROM profiles WHERE id = ?1 AND NOT is_private
             ON CONFLICT (profile_id, hint) DO UPDATE SET shown = shown + 1, last_at = ?3",
            params![profile_id, hint, now],
        )?;
        if counted == 0 {
            return Err(Error::Invalid("hint"));
        }
        Ok(())
    }

    pub fn delete_snapshot(&self, profile_id: Id, id: Id) -> Result<()> {
        self.conn.execute("DELETE FROM snapshots WHERE profile_id = ?1 AND id = ?2", params![profile_id, id])?;
        self.checkpoint().ok();
        Ok(())
    }

    /// Gives one recorded visit the page's current title; single-page apps set it after their URL
    /// changes. Profile and URL must match too, since SQLite reuses the id of a deleted last row.
    pub fn retitle_visit(&self, profile_id: Id, visit: Id, url: &str, title: &str) -> Result<()> {
        self.conn.execute("UPDATE history SET title = ?4 WHERE id = ?2 AND profile_id = ?1 AND url = ?3", params![profile_id, visit, url, title])?;
        Ok(())
    }

    /// Records a visit and returns its id; `typed` when the user opened the address themselves
    /// (address field or bookmark) rather than a page leading there.
    pub fn add_history(&self, profile_id: Id, url: &str, title: &str, at: i64, typed: bool) -> Result<Id> {
        self.conn.execute(
            "INSERT INTO history (profile_id, url, title, visited_at, typed) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![profile_id, url, title, at, typed],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    /// Records many visits in one transaction, leaving out any the profile already has at the
    /// same time; returns how many were added.
    pub fn add_history_bulk<'a>(&self, profile_id: Id, visits: impl IntoIterator<Item = (&'a str, &'a str, i64)>) -> Result<usize> {
        let tx = self.conn.unchecked_transaction()?;
        let mut added = 0;
        {
            let mut stmt = tx.prepare(
                "INSERT INTO history (profile_id, url, title, visited_at) SELECT ?1, ?2, ?3, ?4
                 WHERE NOT EXISTS (SELECT 1 FROM history WHERE profile_id = ?1 AND visited_at = ?4 AND url = ?2)",
            )?;
            for (url, title, at) in visits {
                added += stmt.execute(params![profile_id, url, title, at])?;
            }
        }
        tx.commit()?;
        Ok(added)
    }

    /// Runs `f` in one transaction, committed only when it succeeds.
    pub fn batch<T>(&self, f: impl FnOnce(&Self) -> Result<T>) -> Result<T> {
        let tx = self.conn.unchecked_transaction()?;
        let out = f(self)?;
        tx.commit()?;
        Ok(out)
    }

    /// Most recent visit per URL, newest first, for at most `limit` URLs. Only the latest
    /// `limit * 50` visits are read, so the cost follows the request rather than the size of the
    /// history; a URL last visited before that window is left out.
    pub fn history(&self, profile_id: Id, limit: usize) -> Result<Vec<HistoryEntry>> {
        let mut stmt = self.conn.prepare_cached(HISTORY)?;
        let rows = stmt.query_map(params![profile_id, limit as i64, limit.saturating_mul(50) as i64], |r| {
            Ok(HistoryEntry { url: r.get(0)?, title: r.get(1)?, visited_at: r.get(2)?, visits: r.get(3)?, typed: r.get(4)? })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Keeps `text` (at most `MAX_HISTORY_TEXT` bytes) for one recorded visit, replacing the text
    /// of the profile's earlier visits to the same URL. Profile and URL must match the visit, as
    /// in `retitle_visit`.
    pub fn set_history_text(&self, profile_id: Id, visit: Id, url: &str, text: &str) -> Result<()> {
        if text.len() > MAX_HISTORY_TEXT {
            return Err(Error::Invalid("history text"));
        }
        let tx = self.conn.unchecked_transaction()?;
        tx.execute("DELETE FROM history_text WHERE rowid IN (SELECT id FROM history WHERE profile_id = ?1 AND url = ?2)", params![profile_id, url])?;
        tx.execute(
            "INSERT INTO history_text (rowid, text) SELECT id, ?4 FROM history WHERE id = ?3 AND profile_id = ?1 AND url = ?2",
            params![profile_id, url, visit, text],
        )?;
        tx.commit()?;
        Ok(())
    }

    /// Visits whose kept text contains every word of `query` (the last one as a prefix), best
    /// match first. The words are quoted, so `query` cannot use FTS5 syntax.
    pub fn search_history_text(&self, profile_id: Id, query: &str, limit: usize) -> Result<Vec<HistoryEntry>> {
        let terms: Vec<String> = query
            .split_whitespace()
            .filter(|t| t.chars().any(char::is_alphanumeric))
            .take(8)
            .map(|t| format!("\"{}\"", t.chars().take(64).collect::<String>().replace('"', "\"\"")))
            .collect();
        if terms.is_empty() {
            return Ok(Vec::new());
        }
        let mut stmt = self.conn.prepare_cached(
            "SELECT h.url, h.title, h.visited_at,
                 (SELECT COUNT(*) FROM history v WHERE v.profile_id = h.profile_id AND v.url = h.url),
                 (SELECT SUM(typed) FROM history v WHERE v.profile_id = h.profile_id AND v.url = h.url)
             FROM history_text t JOIN history h ON h.id = t.rowid
             WHERE history_text MATCH ?2 AND h.profile_id = ?1 ORDER BY bm25(history_text) LIMIT ?3",
        )?;
        let rows = stmt.query_map(params![profile_id, terms.join(" ") + "*", limit as i64], |r| {
            Ok(HistoryEntry { url: r.get(0)?, title: r.get(1)?, visited_at: r.get(2)?, visits: r.get(3)?, typed: r.get(4)? })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Forgets the kept text of every profile's visits.
    pub fn clear_history_text(&self) -> Result<()> {
        self.conn.execute("DELETE FROM history_text", [])?;
        self.checkpoint()
    }

    /// Clears visited pages and the site icons, zoom levels, muted sites and hidden elements kept for them; all reveal where the profile went.
    pub fn clear_history(&self, profile_id: Id) -> Result<()> {
        let tx = self.conn.unchecked_transaction()?;
        for table in ["history", "favicons", "site_zoom", "muted_sites", "shield_sites", "zapped_elements"] {
            tx.execute(&format!("DELETE FROM {table} WHERE profile_id = ?1"), [profile_id])?;
        }
        tx.commit()?;
        self.history_changed(profile_id);
        self.checkpoint()
    }

    pub fn delete_history_since(&self, profile_id: Id, since: i64) -> Result<()> {
        self.conn.execute("DELETE FROM history WHERE profile_id = ?1 AND visited_at >= ?2", params![profile_id, since])?;
        self.history_changed(profile_id);
        self.checkpoint()
    }

    /// Drops the site icon and the Shield site count kept for `host`.
    pub fn forget_site_records(&self, profile_id: Id, host: &str) -> Result<()> {
        let tx = self.conn.unchecked_transaction()?;
        for table in ["favicons", "shield_sites"] {
            tx.execute(&format!("DELETE FROM {table} WHERE profile_id = ?1 AND host = ?2"), params![profile_id, host])?;
        }
        tx.commit()?;
        Ok(())
    }

    pub fn delete_history_url(&self, profile_id: Id, url: &str) -> Result<()> {
        self.conn.execute("DELETE FROM history WHERE profile_id = ?1 AND url = ?2", params![profile_id, url])?;
        self.checkpoint()
    }

    pub fn local_day_start(&self, at: i64) -> Result<i64> {
        Ok(self
            .conn
            .query_row("SELECT CAST(strftime('%s', ?1 / 1000, 'unixepoch', 'localtime', 'start of day', 'utc') AS INTEGER) * 1000", [at], |r| r.get(0))?)
    }

    /// Moves on with every write to the settings or the profiles, for caches of what Settings shows.
    pub fn settings_changes(&self) -> u64 {
        self.settings_rev.load(std::sync::atomic::Ordering::Relaxed)
    }

    pub(crate) fn settings_changed(&self) {
        self.settings_rev.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    }

    /// Moves on whenever `profile_id`'s history is cleared or its data reset, so an import running in
    /// batches does not fill it again. Removing one address leaves it, as the import may bring it back anyway.
    pub fn history_changes(&self, profile_id: Id) -> u64 {
        self.history_revs.lock().unwrap_or_else(|e| e.into_inner()).get(&profile_id).copied().unwrap_or(0)
    }

    fn history_changed(&self, profile_id: Id) {
        *self.history_revs.lock().unwrap_or_else(|e| e.into_inner()).entry(profile_id).or_default() += 1;
    }

    /// Moves on with every write to the chats, for the sidebar's list of them.
    pub fn chat_changes(&self) -> u64 {
        self.chats_rev.load(std::sync::atomic::Ordering::Relaxed)
    }

    fn chats_changed(&self) {
        self.chats_rev.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    }

    /// The local time of day of `at` (ms), as HH:MM.
    pub fn local_clock(&self, at: i64) -> Result<String> {
        Ok(self.conn.query_row("SELECT strftime('%H:%M', ?1 / 1000, 'unixepoch', 'localtime')", [at], |r| r.get(0))?)
    }

    /// The local calendar date of `at` (ms), as YYYY-MM-DD.
    pub fn local_date(&self, at: i64) -> Result<String> {
        Ok(self.conn.query_row("SELECT strftime('%Y-%m-%d', ?1 / 1000, 'unixepoch', 'localtime')", [at], |r| r.get(0))?)
    }

    pub fn favicons(&self, profile_id: Id) -> Result<Vec<(String, Vec<u8>)>> {
        let mut stmt = self.conn.prepare("SELECT host, png FROM favicons WHERE profile_id = ?1")?;
        let rows = stmt.query_map([profile_id], |r| Ok((r.get(0)?, r.get(1)?)))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn favicon(&self, profile_id: Id, host: &str) -> Result<Option<Vec<u8>>> {
        let mut stmt = self.conn.prepare_cached("SELECT png FROM favicons WHERE profile_id = ?1 AND host = ?2")?;
        Ok(stmt.query_row(params![profile_id, host], |r| r.get(0)).optional()?)
    }

    pub fn favicon_hosts(&self, profile_id: Id) -> Result<HashSet<String>> {
        let mut stmt = self.conn.prepare("SELECT host FROM favicons WHERE profile_id = ?1")?;
        let rows = stmt.query_map([profile_id], |r| r.get(0))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn set_favicon(&self, profile_id: Id, host: &str, png: &[u8]) -> Result<()> {
        self.conn.execute(
            "INSERT INTO favicons (profile_id, host, png, updated_at) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT (profile_id, host) DO UPDATE SET png = excluded.png, updated_at = excluded.updated_at",
            params![profile_id, host, png, now_ms()],
        )?;
        Ok(())
    }

    /// Stores `png` for `host` unless the profile has an icon for it already, dated as stale so the
    /// first visit fetches the site's own icon in its place.
    pub fn seed_favicon(&self, profile_id: Id, host: &str, png: &[u8]) -> Result<()> {
        self.conn.execute("INSERT OR IGNORE INTO favicons (profile_id, host, png, updated_at) VALUES (?1, ?2, ?3, 0)", params![profile_id, host, png])?;
        Ok(())
    }

    /// Hosts whose icon was stored before `before` (Unix time in milliseconds).
    pub fn stale_favicons(&self, profile_id: Id, before: i64) -> Result<Vec<String>> {
        let mut stmt = self.conn.prepare("SELECT host FROM favicons WHERE profile_id = ?1 AND updated_at < ?2")?;
        let rows = stmt.query_map(params![profile_id, before], |r| r.get(0))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn add_download(&self, profile_id: Id, url: &str, path: &str, state: &str, at: i64) -> Result<()> {
        self.conn.execute(
            "INSERT INTO downloads (profile_id, url, path, state, started_at) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![profile_id, url, path, state, at],
        )?;
        Ok(())
    }

    /// Newest first.
    pub fn downloads(&self, profile_id: Id) -> Result<Vec<Download>> {
        let mut stmt = self.conn.prepare("SELECT id, url, path, state, started_at FROM downloads WHERE profile_id = ?1 ORDER BY started_at DESC, id DESC")?;
        let rows =
            stmt.query_map([profile_id], |r| Ok(Download { id: r.get(0)?, url: r.get(1)?, path: r.get(2)?, state: r.get(3)?, started_at: r.get(4)? }))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn delete_download(&self, profile_id: Id, id: Id) -> Result<()> {
        self.conn.execute("DELETE FROM downloads WHERE profile_id = ?1 AND id = ?2", params![profile_id, id])?;
        self.checkpoint().ok();
        Ok(())
    }

    pub fn clear_downloads(&self, profile_id: Id) -> Result<()> {
        self.conn.execute("DELETE FROM downloads WHERE profile_id = ?1", [profile_id])?;
        self.checkpoint().ok();
        Ok(())
    }

    /// Rewrites download paths inside the folder `from` to the same place under `to`.
    pub fn move_download_paths(&self, from: &str, to: &str) -> Result<usize> {
        Ok(self
            .conn
            .execute("UPDATE downloads SET path = ?2 || substr(path, length(?1) + 1) WHERE substr(path, 1, length(?1) + 1) = ?1 || '/'", params![from, to])?)
    }

    pub fn site_zoom(&self, profile_id: Id, host: &str) -> Result<Option<f64>> {
        Ok(self.conn.query_row("SELECT zoom FROM site_zoom WHERE profile_id = ?1 AND host = ?2", params![profile_id, host], |r| r.get(0)).optional()?)
    }

    pub fn site_zooms(&self, profile_id: Id) -> Result<Vec<(String, f64)>> {
        let mut stmt = self.conn.prepare("SELECT host, zoom FROM site_zoom WHERE profile_id = ?1 ORDER BY host")?;
        let rows = stmt.query_map([profile_id], |r| Ok((r.get(0)?, r.get(1)?)))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// `None` forgets the host's zoom.
    pub fn set_site_zoom(&self, profile_id: Id, host: &str, zoom: Option<f64>) -> Result<()> {
        let Some(zoom) = zoom else {
            self.conn.execute("DELETE FROM site_zoom WHERE profile_id = ?1 AND host = ?2", params![profile_id, host])?;
            self.checkpoint().ok();
            return Ok(());
        };
        self.conn.execute(
            "INSERT INTO site_zoom (profile_id, host, zoom) VALUES (?1, ?2, ?3)
             ON CONFLICT (profile_id, host) DO UPDATE SET zoom = excluded.zoom",
            params![profile_id, host, zoom],
        )?;
        Ok(())
    }

    pub fn clear_site_zooms(&self, profile_id: Id) -> Result<()> {
        self.conn.execute("DELETE FROM site_zoom WHERE profile_id = ?1", [profile_id])?;
        self.checkpoint().ok();
        Ok(())
    }

    pub fn muted_sites(&self, profile_id: Id) -> Result<Vec<String>> {
        let mut stmt = self.conn.prepare("SELECT host FROM muted_sites WHERE profile_id = ?1 ORDER BY host")?;
        let rows = stmt.query_map([profile_id], |r| r.get(0))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn set_site_muted(&self, profile_id: Id, host: &str, muted: bool) -> Result<()> {
        if muted {
            self.conn.execute("INSERT OR IGNORE INTO muted_sites (profile_id, host) VALUES (?1, ?2)", params![profile_id, host])?;
        } else {
            self.conn.execute("DELETE FROM muted_sites WHERE profile_id = ?1 AND host = ?2", params![profile_id, host])?;
            self.checkpoint().ok();
        }
        Ok(())
    }

    /// Hosts where ad, tracker and cookie-banner blocking is off in this profile.
    pub fn paused_sites(&self, profile_id: Id) -> Result<Vec<String>> {
        let mut stmt = self.conn.prepare("SELECT host FROM paused_sites WHERE profile_id = ?1 ORDER BY host")?;
        let rows = stmt.query_map([profile_id], |r| r.get(0))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn set_site_paused(&self, profile_id: Id, host: &str, paused: bool) -> Result<()> {
        if paused {
            self.conn.execute("INSERT OR IGNORE INTO paused_sites (profile_id, host) VALUES (?1, ?2)", params![profile_id, host])?;
        } else {
            self.conn.execute("DELETE FROM paused_sites WHERE profile_id = ?1 AND host = ?2", params![profile_id, host])?;
            self.checkpoint().ok();
        }
        Ok(())
    }

    /// Hidden elements as (host, selector), by host in the order they were hidden.
    pub fn zapped_elements(&self, profile_id: Id) -> Result<Vec<(String, String)>> {
        let mut stmt = self.conn.prepare("SELECT host, selector FROM zapped_elements WHERE profile_id = ?1 ORDER BY host, rowid")?;
        let rows = stmt.query_map([profile_id], |r| Ok((r.get(0)?, r.get(1)?)))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Callers check `selector` with `shield::lists::valid_zap` first.
    pub fn zap_element(&self, profile_id: Id, host: &str, selector: &str) -> Result<()> {
        self.conn.execute("INSERT OR IGNORE INTO zapped_elements (profile_id, host, selector) VALUES (?1, ?2, ?3)", params![profile_id, host, selector])?;
        Ok(())
    }

    /// Shows one hidden element of `host` again, or all of them with `None`.
    pub fn unzap_element(&self, profile_id: Id, host: &str, selector: Option<&str>) -> Result<()> {
        self.conn.execute(
            "DELETE FROM zapped_elements WHERE profile_id = ?1 AND host = ?2 AND (?3 IS NULL OR selector = ?3)",
            params![profile_id, host, selector],
        )?;
        self.checkpoint().ok();
        Ok(())
    }

    /// Hosts with their own style sheet in this profile.
    pub fn site_css(&self, profile_id: Id) -> Result<Vec<(String, String)>> {
        let mut stmt = self.conn.prepare("SELECT host, css FROM site_css WHERE profile_id = ?1 ORDER BY host")?;
        let rows = stmt.query_map([profile_id], |r| Ok((r.get(0)?, r.get(1)?)))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Blank `css` removes the host's style sheet; more than `MAX_SITE_CSS` bytes is refused.
    pub fn set_site_css(&self, profile_id: Id, host: &str, css: &str) -> Result<()> {
        if css.len() > MAX_SITE_CSS {
            return Err(Error::Invalid("site CSS over 64 KiB"));
        }
        if css.trim().is_empty() {
            self.conn.execute("DELETE FROM site_css WHERE profile_id = ?1 AND host = ?2", params![profile_id, host])?;
        } else {
            self.conn.execute(
                "INSERT INTO site_css (profile_id, host, css) VALUES (?1, ?2, ?3)
                 ON CONFLICT (profile_id, host) DO UPDATE SET css = excluded.css",
                params![profile_id, host, css],
            )?;
        }
        self.checkpoint().ok();
        Ok(())
    }

    /// The profile's site scripts, switched on or off, by host.
    pub fn site_scripts(&self, profile_id: Id) -> Result<Vec<SiteScript>> {
        let mut stmt = self.conn.prepare("SELECT host, js, enabled FROM site_scripts WHERE profile_id = ?1 ORDER BY host")?;
        let rows = stmt.query_map([profile_id], |r| Ok(SiteScript { host: r.get(0)?, js: r.get(1)?, enabled: r.get(2)? }))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn site_script_for(&self, profile_id: Id, host: &str) -> Result<Option<SiteScript>> {
        Ok(self
            .conn
            .query_row("SELECT host, js, enabled FROM site_scripts WHERE profile_id = ?1 AND host = ?2", params![profile_id, host], |r| {
                Ok(SiteScript { host: r.get(0)?, js: r.get(1)?, enabled: r.get(2)? })
            })
            .optional()?)
    }

    /// Saves the host's script; a new one starts switched off, an edited one keeps its switch.
    /// Blank `js` removes it; more than `MAX_SITE_SCRIPT` bytes is refused.
    pub fn set_site_script(&self, profile_id: Id, host: &str, js: &str) -> Result<()> {
        site_script_input(host, js)?;
        if js.trim().is_empty() {
            self.conn.execute("DELETE FROM site_scripts WHERE profile_id = ?1 AND host = ?2", params![profile_id, host])?;
        } else {
            self.conn.execute(
                "INSERT INTO site_scripts (profile_id, host, js) VALUES (?1, ?2, ?3)
                 ON CONFLICT (profile_id, host) DO UPDATE SET js = excluded.js",
                params![profile_id, host, js],
            )?;
        }
        self.checkpoint().ok();
        Ok(())
    }

    /// Saves a script that arrived from elsewhere (an import), switched off, replacing the host's own.
    pub fn import_site_script(&self, profile_id: Id, host: &str, js: &str) -> Result<()> {
        site_script_input(host, js)?;
        if js.trim().is_empty() {
            return Ok(());
        }
        self.conn.execute(
            "INSERT INTO site_scripts (profile_id, host, js, enabled) VALUES (?1, ?2, ?3, 0)
             ON CONFLICT (profile_id, host) DO UPDATE SET js = excluded.js, enabled = 0",
            params![profile_id, host, js],
        )?;
        Ok(())
    }

    pub fn set_site_script_enabled(&self, profile_id: Id, host: &str, enabled: bool) -> Result<()> {
        self.conn.execute("UPDATE site_scripts SET enabled = ?3 WHERE profile_id = ?1 AND host = ?2", params![profile_id, host, enabled])?;
        Ok(())
    }

    /// Whether the user switched on one of the assistant's features (`feature`, a short name) in
    /// this profile; each is off until they do.
    pub fn ai_feature(&self, profile_id: Id, feature: &str) -> bool {
        self.conn
            .query_row("SELECT 1 FROM ai_features WHERE profile_id = ?1 AND feature = ?2", params![profile_id, feature], |_| Ok(()))
            .optional()
            .ok()
            .flatten()
            .is_some()
    }

    pub fn set_ai_feature(&self, profile_id: Id, feature: &str, on: bool) -> Result<()> {
        if on {
            self.conn.execute("INSERT OR IGNORE INTO ai_features (profile_id, feature) VALUES (?1, ?2)", params![profile_id, feature])?;
        } else {
            self.conn.execute("DELETE FROM ai_features WHERE profile_id = ?1 AND feature = ?2", params![profile_id, feature])?;
        }
        self.settings_changed();
        Ok(())
    }

    /// Hosts this profile shows in forced dark mode.
    /// One site's style sheet, empty when it has none.
    pub fn site_css_for(&self, profile_id: Id, host: &str) -> Result<String> {
        Ok(self
            .conn
            .query_row("SELECT css FROM site_css WHERE profile_id = ?1 AND host = ?2", params![profile_id, host], |r| r.get(0))
            .optional()?
            .unwrap_or_default())
    }

    pub fn site_is_dark(&self, profile_id: Id, host: &str) -> Result<bool> {
        Ok(self.conn.query_row("SELECT 1 FROM site_dark WHERE profile_id = ?1 AND host = ?2", params![profile_id, host], |_| Ok(())).optional()?.is_some())
    }

    pub fn dark_sites(&self, profile_id: Id) -> Result<Vec<String>> {
        let mut stmt = self.conn.prepare("SELECT host FROM site_dark WHERE profile_id = ?1 ORDER BY host")?;
        let rows = stmt.query_map([profile_id], |r| r.get(0))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn set_site_dark(&self, profile_id: Id, host: &str, dark: bool) -> Result<()> {
        if dark {
            self.conn.execute("INSERT OR IGNORE INTO site_dark (profile_id, host) VALUES (?1, ?2)", params![profile_id, host])?;
        } else {
            self.conn.execute("DELETE FROM site_dark WHERE profile_id = ?1 AND host = ?2", params![profile_id, host])?;
            self.checkpoint().ok();
        }
        Ok(())
    }

    pub fn site_override(&self, profile_id: Id, host: &str) -> Result<Option<ShieldLevel>> {
        let level: Option<String> = self
            .conn
            .query_row("SELECT shield_level FROM site_overrides WHERE profile_id = ?1 AND host = ?2", params![profile_id, host], |r| r.get(0))
            .optional()?;
        level.map(|l| ShieldLevel::parse(&l).ok_or(Error::Invalid("shield level"))).transpose()
    }

    pub fn site_overrides(&self, profile_id: Id) -> Result<Vec<(String, ShieldLevel)>> {
        let mut stmt = self.conn.prepare("SELECT host, shield_level FROM site_overrides WHERE profile_id = ?1")?;
        let rows = stmt.query_map([profile_id], |r| {
            let level: String = r.get(1)?;
            Ok((r.get(0)?, ShieldLevel::parse(&level).ok_or_else(|| invalid(1))?))
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn set_site_override(&self, profile_id: Id, host: &str, level: Option<ShieldLevel>) -> Result<()> {
        match level {
            Some(level) => self.conn.execute(
                "INSERT INTO site_overrides (profile_id, host, shield_level) VALUES (?1, ?2, ?3)
                 ON CONFLICT (profile_id, host) DO UPDATE SET shield_level = excluded.shield_level",
                params![profile_id, host, level.as_str()],
            )?,
            None => self.conn.execute("DELETE FROM site_overrides WHERE profile_id = ?1 AND host = ?2", params![profile_id, host])?,
        };
        Ok(())
    }

    pub fn permission(&self, profile_id: Id, origin: &str, kind: &str) -> Result<Option<String>> {
        Ok(self
            .conn
            .query_row("SELECT decision FROM permissions WHERE profile_id = ?1 AND origin = ?2 AND kind = ?3", params![profile_id, origin, kind], |r| r.get(0))
            .optional()?)
    }

    pub fn set_permission(&self, profile_id: Id, origin: &str, kind: &str, decision: &str) -> Result<()> {
        self.conn.execute(
            "INSERT INTO permissions (profile_id, origin, kind, decision) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT (profile_id, origin, kind) DO UPDATE SET decision = excluded.decision",
            params![profile_id, origin, kind, decision],
        )?;
        Ok(())
    }

    /// The profile's remembered permissions: origin, kind and decision.
    pub fn permissions(&self, profile_id: Id) -> Result<Vec<(String, String, String)>> {
        let mut stmt = self.conn.prepare("SELECT origin, kind, decision FROM permissions WHERE profile_id = ?1 ORDER BY origin, kind")?;
        let rows = stmt.query_map([profile_id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// The certificates the user confirmed despite a certificate error: host, port and SHA-256 fingerprint.
    pub fn cert_exceptions(&self, profile_id: Id) -> Result<Vec<(String, u16, String)>> {
        let mut stmt = self.conn.prepare("SELECT host, port, fingerprint FROM cert_exceptions WHERE profile_id = ?1 ORDER BY host, port")?;
        let rows = stmt.query_map([profile_id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Keeps one certificate per host and port; a new one replaces the old.
    pub fn set_cert_exception(&self, profile_id: Id, host: &str, port: u16, fingerprint: &str) -> Result<()> {
        self.conn.execute(
            "INSERT INTO cert_exceptions (profile_id, host, port, fingerprint) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT (profile_id, host, port) DO UPDATE SET fingerprint = excluded.fingerprint",
            params![profile_id, host, port, fingerprint],
        )?;
        Ok(())
    }

    pub fn delete_cert_exception(&self, profile_id: Id, host: &str, port: u16) -> Result<()> {
        self.conn.execute("DELETE FROM cert_exceptions WHERE profile_id = ?1 AND host = ?2 AND port = ?3", params![profile_id, host, port])?;
        self.checkpoint().ok();
        Ok(())
    }

    /// Every exception of the profile, as clearing its site data takes them.
    pub fn clear_cert_exceptions(&self, profile_id: Id) -> Result<()> {
        self.conn.execute("DELETE FROM cert_exceptions WHERE profile_id = ?1", [profile_id])?;
        self.checkpoint().ok();
        Ok(())
    }

    /// Clear Site Data: the host's exceptions on every port go with its other data.
    pub fn delete_cert_exceptions_of(&self, profile_id: Id, host: &str) -> Result<()> {
        self.conn.execute("DELETE FROM cert_exceptions WHERE profile_id = ?1 AND host = ?2", params![profile_id, host.to_ascii_lowercase()])?;
        self.checkpoint().ok();
        Ok(())
    }

    pub fn delete_permission(&self, profile_id: Id, origin: &str, kind: &str) -> Result<()> {
        self.conn.execute("DELETE FROM permissions WHERE profile_id = ?1 AND origin = ?2 AND kind = ?3", params![profile_id, origin, kind])?;
        self.checkpoint().ok();
        Ok(())
    }

    /// All rows of one profile as JSON, one array per table; blobs are hex strings.
    pub fn export_profile(&self, profile_id: Id) -> Result<String> {
        use rusqlite::types::ValueRef;
        use serde_json::{Map, Value};
        use std::fmt::Write;
        let mut out = Map::new();
        for (table, filter) in PROFILE_TABLES {
            // An FTS5 table's `*` leaves out the rowid, which links the text to its visit.
            let columns = if table == "history_text" { "rowid AS history_id, text" } else { "*" };
            let mut stmt = self.conn.prepare(&format!("SELECT {columns} FROM {table} WHERE {filter}"))?;
            let columns: Vec<String> = stmt.column_names().map(str::to_owned).collect();
            let rows = stmt.query_map([profile_id], |r| {
                let mut row = Map::new();
                for (i, name) in columns.iter().enumerate() {
                    let value = match r.get_ref(i)? {
                        ValueRef::Null => Value::Null,
                        ValueRef::Integer(n) => n.into(),
                        ValueRef::Real(f) => f.into(),
                        ValueRef::Text(t) => String::from_utf8_lossy(t).into(),
                        ValueRef::Blob(b) => b
                            .iter()
                            .fold(String::with_capacity(b.len() * 2), |mut hex, x| {
                                let _ = write!(hex, "{x:02x}");
                                hex
                            })
                            .into(),
                    };
                    row.insert(name.clone(), value);
                }
                Ok(Value::Object(row))
            })?;
            out.insert(table.to_owned(), Value::Array(rows.collect::<rusqlite::Result<_>>()?));
        }
        Ok(serde_json::to_string_pretty(&Value::Object(out)).unwrap_or_default())
    }

    /// Deletes every row of the profile except the profile itself, extensions included.
    pub fn empty_profile(&self, profile_id: Id) -> Result<()> {
        let tx = self.conn.unchecked_transaction()?;
        for (table, filter) in PROFILE_TABLES.iter().skip(1).rev() {
            tx.execute(&format!("DELETE FROM {table} WHERE {filter}"), [profile_id])?;
        }
        tx.commit()?;
        self.chats_changed();
        self.history_changed(profile_id);
        self.checkpoint().ok();
        Ok(())
    }

    /// Deletes every row of the profile except the profile itself, then gives it one empty space.
    pub fn reset_profile(&self, profile_id: Id, space_name: &str) -> Result<Space> {
        let tx = self.conn.unchecked_transaction()?;
        tx.execute("UPDATE password_vaults SET profile_id = NULL WHERE profile_id = ?1", [profile_id])?;
        for (table, filter) in PROFILE_TABLES.iter().skip(1).rev().filter(|(t, _)| !KEPT_ON_RESET.contains(t)) {
            tx.execute(&format!("DELETE FROM {table} WHERE {filter}"), [profile_id])?;
        }
        tx.execute("INSERT INTO spaces (profile_id, name, icon, position) VALUES (?1, ?2, '', 0)", params![profile_id, space_name])?;
        let space = Space {
            id: tx.last_insert_rowid(),
            profile_id,
            name: space_name.to_owned(),
            icon: String::new(),
            position: 0,
            color: String::new(),
            schedule: Schedule::default(),
            hidden: false,
            theme_id: None,
            data_store_uuid: None,
        };
        tx.commit()?;
        self.chats_changed();
        self.history_changed(profile_id);
        self.checkpoint().ok();
        Ok(space)
    }

    pub fn extensions(&self, profile_id: Id) -> Result<Vec<InstalledExtension>> {
        let mut stmt = self.conn.prepare(&format!("SELECT {EXTENSION_COLUMNS} FROM extensions WHERE profile_id = ?1 ORDER BY id"))?;
        let rows = stmt.query_map([profile_id], extension_row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Every installed path of every profile, for the launch sweep.
    pub fn extension_paths(&self) -> Result<Vec<String>> {
        let mut stmt = self.conn.prepare("SELECT path FROM extensions")?;
        let rows = stmt.query_map([], |r| r.get(0))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Inserts or replaces the row of `e.install_id`; an update keeps the install id.
    pub fn put_extension(&self, e: &InstalledExtension) -> Result<()> {
        self.conn.execute(
            &format!(
                "INSERT INTO extensions ({EXTENSION_COLUMNS}) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16)
             ON CONFLICT (profile_id, install_id) DO UPDATE SET source = ?3, path = ?4, name = ?5, version = ?6, sha256 = ?7,
             archive_sha256 = ?8, permissions = ?9, enabled = ?10, all_sites = ?11, owner_id = ?12, asset = ?13, release_tag = ?14, tarn_runtime = ?15,
             api_switches = ?16"
            ),
            params![
                e.profile_id,
                e.install_id,
                e.source,
                e.path,
                e.name,
                e.version,
                e.sha256,
                e.archive_sha256,
                e.permissions,
                e.enabled,
                e.all_sites,
                e.owner_id,
                e.asset,
                e.release_tag,
                e.tarn_runtime,
                e.api_switches
            ],
        )?;
        Ok(())
    }

    /// The key `storage.sync` of an install is kept under in `extension_storage`.
    pub fn sync_key(install_id: &str) -> String {
        format!("{install_id}#sync")
    }

    /// The key the network rules an install added while it ran are kept under in `extension_storage`.
    pub fn rules_key(install_id: &str) -> String {
        format!("{install_id}#rules")
    }

    /// Deletes the install and every host decision and stored item kept for it.
    pub fn delete_extension(&self, profile_id: Id, install_id: &str) -> Result<()> {
        let tx = self.conn.unchecked_transaction()?;
        tx.execute("DELETE FROM extension_permissions WHERE profile_id = ?1 AND install_id = ?2", params![profile_id, install_id])?;
        tx.execute("DELETE FROM extension_page_origins WHERE profile_id = ?1 AND install_id = ?2", params![profile_id, install_id])?;
        tx.execute(
            "DELETE FROM extension_storage WHERE profile_id = ?1 AND (install_id = ?2 OR install_id = ?3 OR install_id = ?4)",
            params![profile_id, install_id, Self::sync_key(install_id), Self::rules_key(install_id)],
        )?;
        tx.execute("DELETE FROM extensions WHERE profile_id = ?1 AND install_id = ?2", params![profile_id, install_id])?;
        tx.commit()?;
        Ok(())
    }

    /// Host decisions for one install: (host, allowed).
    pub fn extension_hosts(&self, profile_id: Id, install_id: &str) -> Result<Vec<(String, bool)>> {
        let mut stmt =
            self.conn.prepare("SELECT host, decision = 'allow' FROM extension_permissions WHERE profile_id = ?1 AND install_id = ?2 ORDER BY host")?;
        let rows = stmt.query_map(params![profile_id, install_id], |r| Ok((r.get(0)?, r.get(1)?)))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn set_extension_host(&self, profile_id: Id, install_id: &str, host: &str, allow: bool) -> Result<()> {
        self.conn.execute(
            "INSERT OR REPLACE INTO extension_permissions (profile_id, install_id, host, decision) VALUES (?1, ?2, ?3, ?4)",
            params![profile_id, install_id, host, if allow { "allow" } else { "deny" }],
        )?;
        Ok(())
    }

    /// Keeps only the decisions whose host passes `keep`, for an update that no longer asks for the others.
    pub fn retain_extension_hosts(&self, profile_id: Id, install_id: &str, keep: impl Fn(&str) -> bool) -> Result<()> {
        for (host, _) in self.extension_hosts(profile_id, install_id)? {
            if !keep(&host) {
                self.conn.execute(
                    "DELETE FROM extension_permissions WHERE profile_id = ?1 AND install_id = ?2 AND host = ?3",
                    params![profile_id, install_id, host],
                )?;
            }
        }
        Ok(())
    }

    /// The servers the user granted an install's own pages: `scheme://host:port`, or `*` for every site.
    pub fn extension_page_origins(&self, profile_id: Id, install_id: &str) -> Result<Vec<String>> {
        let mut stmt = self.conn.prepare("SELECT origin FROM extension_page_origins WHERE profile_id = ?1 AND install_id = ?2 ORDER BY origin")?;
        let rows = stmt.query_map(params![profile_id, install_id], |r| r.get(0))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Whether the stored grants changed.
    pub fn set_extension_page_origin(&self, profile_id: Id, install_id: &str, origin: &str, granted: bool) -> Result<bool> {
        let sql = if granted {
            "INSERT OR IGNORE INTO extension_page_origins (profile_id, install_id, origin) VALUES (?1, ?2, ?3)"
        } else {
            "DELETE FROM extension_page_origins WHERE profile_id = ?1 AND install_id = ?2 AND origin = ?3"
        };
        Ok(self.conn.execute(sql, params![profile_id, install_id, origin])? > 0)
    }

    /// Keeps only the server grants that pass `keep`, for an update that no longer asks for the others.
    pub fn retain_extension_page_origins(&self, profile_id: Id, install_id: &str, keep: impl Fn(&str) -> bool) -> Result<()> {
        for origin in self.extension_page_origins(profile_id, install_id)? {
            if !keep(&origin) {
                self.set_extension_page_origin(profile_id, install_id, &origin, false)?;
            }
        }
        Ok(())
    }

    /// One storage area of an install: (key, JSON value). `storage.local` is kept under the install id, `storage.sync` under `<install id>#sync`.
    pub fn extension_storage(&self, profile_id: Id, install_id: &str) -> Result<Vec<(String, String)>> {
        let mut stmt = self.conn.prepare("SELECT key, value FROM extension_storage WHERE profile_id = ?1 AND install_id = ?2 ORDER BY key")?;
        let rows = stmt.query_map(params![profile_id, install_id], |r| Ok((r.get(0)?, r.get(1)?)))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Writes all `changes` or none; `None` removes the key.
    pub fn change_extension_storage(&self, profile_id: Id, install_id: &str, changes: &[(String, Option<String>)]) -> Result<()> {
        let tx = self.conn.unchecked_transaction()?;
        for (key, value) in changes {
            match value {
                Some(value) => tx.execute(
                    "INSERT OR REPLACE INTO extension_storage (profile_id, install_id, key, value) VALUES (?1, ?2, ?3, ?4)",
                    params![profile_id, install_id, key, value],
                )?,
                None => {
                    tx.execute("DELETE FROM extension_storage WHERE profile_id = ?1 AND install_id = ?2 AND key = ?3", params![profile_id, install_id, key])?
                }
            };
        }
        tx.commit()?;
        Ok(())
    }

    /// With `secure_delete`, deleted rows are zeroed in the database; this also clears them from the WAL.
    /// Only this connection opens the file, so it is busy only while one of its own statements runs;
    /// deleting callers ignore that rather than report a delete that happened as failed.
    fn checkpoint(&self) -> Result<()> {
        let busy: i64 = self.conn.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |r| r.get(0))?;
        if busy != 0 {
            return Err(Error::Invalid("checkpoint busy"));
        }
        Ok(())
    }

    /// How many rows this store has written so far: another window's lists are stale once it grew.
    pub fn changes(&self) -> u64 {
        self.conn.total_changes()
    }

    pub fn windows(&self) -> Result<Vec<SavedWindow>> {
        let mut stmt = self.conn.prepare("SELECT id, web_engine, x, y, width, height, space_id, active_tab_id, position FROM windows ORDER BY position")?;
        let rows = stmt.query_map([], |r| {
            Ok(SavedWindow {
                id: r.get(0)?,
                web_engine: r.get::<_, Option<String>>(1)?.and_then(|e| WebEngine::parse(&e)),
                x: r.get(2)?,
                y: r.get(3)?,
                width: r.get(4)?,
                height: r.get(5)?,
                space_id: r.get(6)?,
                active_tab_id: r.get(7)?,
                position: r.get(8)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Adds `window` after the others; its `id` and `position` are assigned here.
    pub fn create_window(&self, window: &SavedWindow) -> Result<SavedWindow> {
        let (id, position) = self.conn.query_row(
            "INSERT INTO windows (web_engine, x, y, width, height, space_id, active_tab_id, position)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, (SELECT COALESCE(MAX(position) + 1, 0) FROM windows))
             RETURNING id, position",
            params![window.web_engine.map(WebEngine::as_str), window.x, window.y, window.width, window.height, window.space_id, window.active_tab_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        Ok(SavedWindow { id, position, ..window.clone() })
    }

    /// Saves frame, space and active tab; the engine is fixed when the window is created.
    pub fn update_window(&self, window: &SavedWindow) -> Result<()> {
        self.conn.execute(
            "UPDATE windows SET x = ?2, y = ?3, width = ?4, height = ?5, space_id = ?6, active_tab_id = ?7 WHERE id = ?1",
            params![window.id, window.x, window.y, window.width, window.height, window.space_id, window.active_tab_id],
        )?;
        Ok(())
    }

    pub fn delete_window(&self, id: Id) -> Result<()> {
        self.conn.execute("DELETE FROM windows WHERE id = ?1", [id])?;
        Ok(())
    }

    /// Installed and user-made themes, oldest first.
    pub fn themes(&self) -> Result<Vec<InstalledTheme>> {
        let mut stmt = self.conn.prepare(&format!("SELECT {THEME_COLUMNS} FROM themes ORDER BY id"))?;
        let rows = stmt.query_map([], theme_row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn theme(&self, id: Id) -> Result<Option<InstalledTheme>> {
        Ok(self.conn.query_row(&format!("SELECT {THEME_COLUMNS} FROM themes WHERE id = ?1"), [id], theme_row).optional()?)
    }

    /// Inserts `t` when its id is 0, else replaces that row; returns the row's id. CSS over
    /// `MAX_THEME_CSS` bytes is refused.
    pub fn put_theme(&self, t: &InstalledTheme) -> Result<Id> {
        if t.css.len() > MAX_THEME_CSS {
            return Err(Error::Invalid("theme over 256 KiB"));
        }
        let values = params![t.source, t.repo_id, t.owner_id, t.tag, t.name, t.version, t.scheme, t.css, t.sha256, t.page_css, t.installed_at];
        if t.id == 0 {
            self.conn.execute(
                "INSERT INTO themes (source, repo_id, owner_id, tag, name, version, scheme, css, sha256, page_css, installed_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
                values,
            )?;
            Ok(self.conn.last_insert_rowid())
        } else {
            let changed = self.conn.execute(
                "UPDATE themes SET source = ?1, repo_id = ?2, owner_id = ?3, tag = ?4, name = ?5, version = ?6, scheme = ?7,
                 css = ?8, sha256 = ?9, page_css = ?10, installed_at = ?11 WHERE id = ?12",
                params![t.source, t.repo_id, t.owner_id, t.tag, t.name, t.version, t.scheme, t.css, t.sha256, t.page_css, t.installed_at, t.id],
            )?;
            if changed == 0 {
                return Err(Error::Invalid("theme"));
            }
            Ok(t.id)
        }
    }

    pub fn delete_theme(&self, id: Id) -> Result<()> {
        self.conn.execute("DELETE FROM themes WHERE id = ?1", [id])?;
        Ok(())
    }

    /// Installed search bar effects, oldest first.
    pub fn effects(&self) -> Result<Vec<InstalledEffect>> {
        let mut stmt = self.conn.prepare(&format!("SELECT {EFFECT_COLUMNS} FROM effects ORDER BY id"))?;
        let rows = stmt.query_map([], effect_row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn effect(&self, id: Id) -> Result<Option<InstalledEffect>> {
        Ok(self.conn.query_row(&format!("SELECT {EFFECT_COLUMNS} FROM effects WHERE id = ?1"), [id], effect_row).optional()?)
    }

    /// Inserts `e` when its id is 0, else replaces that row; returns the row's id. CSS over
    /// `MAX_EFFECT_CSS` bytes is refused.
    pub fn put_effect(&self, e: &InstalledEffect) -> Result<Id> {
        if e.css.len() > MAX_EFFECT_CSS {
            return Err(Error::Invalid("effect over 16 KiB"));
        }
        let values = params![e.source, e.repo_id, e.owner_id, e.tag, e.name, e.author, e.version, e.kind, e.css, e.sha256, e.installed_at, e.updated_at];
        if e.id == 0 {
            self.conn.execute(
                "INSERT INTO effects (source, repo_id, owner_id, tag, name, author, version, kind, css, sha256, installed_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
                values,
            )?;
            return Ok(self.conn.last_insert_rowid());
        }
        let changed = self.conn.execute(
            "UPDATE effects SET source = ?1, repo_id = ?2, owner_id = ?3, tag = ?4, name = ?5, author = ?6, version = ?7, kind = ?8,
             css = ?9, sha256 = ?10, installed_at = ?11, updated_at = ?12 WHERE id = ?13",
            params![e.source, e.repo_id, e.owner_id, e.tag, e.name, e.author, e.version, e.kind, e.css, e.sha256, e.installed_at, e.updated_at, e.id],
        )?;
        if changed == 0 {
            return Err(Error::Invalid("effect"));
        }
        Ok(e.id)
    }

    pub fn delete_effect(&self, id: Id) -> Result<()> {
        self.conn.execute("DELETE FROM effects WHERE id = ?1", [id])?;
        Ok(())
    }

    /// Installed start page backdrops, oldest first.
    pub fn backdrops(&self) -> Result<Vec<InstalledBackdrop>> {
        let mut stmt = self.conn.prepare(&format!("SELECT {BACKDROP_COLUMNS} FROM backdrops ORDER BY id"))?;
        let rows = stmt.query_map([], backdrop_row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn backdrop(&self, id: Id) -> Result<Option<InstalledBackdrop>> {
        Ok(self.conn.query_row(&format!("SELECT {BACKDROP_COLUMNS} FROM backdrops WHERE id = ?1"), [id], backdrop_row).optional()?)
    }

    /// Inserts `b` when its id is 0, else replaces that row; returns the row's id. CSS over
    /// `MAX_BACKDROP_CSS` bytes is refused.
    pub fn put_backdrop(&self, b: &InstalledBackdrop) -> Result<Id> {
        if b.css.len() > MAX_BACKDROP_CSS {
            return Err(Error::Invalid("backdrop over 256 KiB"));
        }
        if b.id == 0 {
            self.conn.execute(
                "INSERT INTO backdrops (source, repo_id, owner_id, tag, name, author, version, css, sha256, installed_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
                params![b.source, b.repo_id, b.owner_id, b.tag, b.name, b.author, b.version, b.css, b.sha256, b.installed_at, b.updated_at],
            )?;
            return Ok(self.conn.last_insert_rowid());
        }
        let changed = self.conn.execute(
            "UPDATE backdrops SET source = ?1, repo_id = ?2, owner_id = ?3, tag = ?4, name = ?5, author = ?6, version = ?7,
             css = ?8, sha256 = ?9, installed_at = ?10, updated_at = ?11 WHERE id = ?12",
            params![b.source, b.repo_id, b.owner_id, b.tag, b.name, b.author, b.version, b.css, b.sha256, b.installed_at, b.updated_at, b.id],
        )?;
        if changed == 0 {
            return Err(Error::Invalid("backdrop"));
        }
        Ok(b.id)
    }

    pub fn delete_backdrop(&self, id: Id) -> Result<()> {
        self.conn.execute("DELETE FROM backdrops WHERE id = ?1", [id])?;
        Ok(())
    }

    /// App-wide settings that belong to no profile, such as the filter-list update switch.
    pub fn setting(&self, key: &str) -> Result<Option<String>> {
        Ok(self.conn.query_row("SELECT value FROM settings WHERE key = ?1", [key], |r| r.get(0)).optional()?)
    }

    /// Every setting whose key starts with `prefix`.
    pub fn settings_with_prefix(&self, prefix: &str) -> Result<Vec<(String, String)>> {
        let mut stmt = self.conn.prepare("SELECT key, value FROM settings WHERE substr(key, 1, length(?1)) = ?1")?;
        let rows = stmt.query_map([prefix], |r| Ok((r.get(0)?, r.get(1)?)))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn delete_setting(&self, key: &str) -> Result<()> {
        self.conn.execute("DELETE FROM settings WHERE key = ?1", [key])?;
        self.settings_changed();
        Ok(())
    }

    pub fn set_setting(&self, key: &str, value: &str) -> Result<()> {
        self.conn.execute("INSERT INTO settings (key, value) VALUES (?1, ?2) ON CONFLICT (key) DO UPDATE SET value = excluded.value", params![key, value])?;
        self.settings_changed();
        Ok(())
    }
}

fn theme_row(r: &Row) -> rusqlite::Result<InstalledTheme> {
    Ok(InstalledTheme {
        id: r.get(0)?,
        source: r.get(1)?,
        repo_id: r.get(2)?,
        owner_id: r.get(3)?,
        tag: r.get(4)?,
        name: r.get(5)?,
        version: r.get(6)?,
        scheme: r.get(7)?,
        css: r.get(8)?,
        sha256: r.get(9)?,
        page_css: r.get(10)?,
        installed_at: r.get(11)?,
    })
}

fn effect_row(r: &Row) -> rusqlite::Result<InstalledEffect> {
    Ok(InstalledEffect {
        id: r.get(0)?,
        source: r.get(1)?,
        repo_id: r.get(2)?,
        owner_id: r.get(3)?,
        tag: r.get(4)?,
        name: r.get(5)?,
        author: r.get(6)?,
        version: r.get(7)?,
        kind: r.get(8)?,
        css: r.get(9)?,
        sha256: r.get(10)?,
        installed_at: r.get(11)?,
        updated_at: r.get(12)?,
    })
}

fn backdrop_row(r: &Row) -> rusqlite::Result<InstalledBackdrop> {
    Ok(InstalledBackdrop {
        id: r.get(0)?,
        source: r.get(1)?,
        repo_id: r.get(2)?,
        owner_id: r.get(3)?,
        tag: r.get(4)?,
        name: r.get(5)?,
        author: r.get(6)?,
        version: r.get(7)?,
        css: r.get(8)?,
        sha256: r.get(9)?,
        installed_at: r.get(10)?,
        updated_at: r.get(11)?,
    })
}

fn extension_row(r: &Row) -> rusqlite::Result<InstalledExtension> {
    Ok(InstalledExtension {
        profile_id: r.get(0)?,
        install_id: r.get(1)?,
        source: r.get(2)?,
        path: r.get(3)?,
        name: r.get(4)?,
        version: r.get(5)?,
        sha256: r.get(6)?,
        archive_sha256: r.get(7)?,
        permissions: r.get(8)?,
        enabled: r.get(9)?,
        all_sites: r.get(10)?,
        owner_id: r.get(11)?,
        asset: r.get(12)?,
        release_tag: r.get(13)?,
        tarn_runtime: r.get(14)?,
        api_switches: r.get(15)?,
    })
}

fn now_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64)
}

fn profile_row(r: &Row) -> rusqlite::Result<Profile> {
    let level: String = r.get(3)?;
    Ok(Profile {
        id: r.get(0)?,
        name: r.get(1)?,
        data_store_uuid: r.get(2)?,
        shield_level: ShieldLevel::parse(&level).ok_or_else(|| invalid(3))?,
        ai_enabled: r.get(4)?,
        is_private: r.get(5)?,
        is_dev: r.get(6)?,
        color: r.get(7)?,
    })
}

fn space_row(r: &Row) -> rusqlite::Result<Space> {
    Ok(Space {
        id: r.get(0)?,
        profile_id: r.get(1)?,
        name: r.get(2)?,
        icon: r.get(3)?,
        position: r.get(4)?,
        color: r.get(5)?,
        // Out-of-range values are masked, so one bad row cannot hide a profile's spaces.
        schedule: Schedule {
            days: (r.get::<_, i64>(6)? & 0x7f) as u8,
            start: r.get::<_, i64>(7)?.rem_euclid(24) as u8,
            end: r.get::<_, i64>(8)?.rem_euclid(24) as u8,
        },
        hidden: r.get(9)?,
        theme_id: r.get(10)?,
        data_store_uuid: r.get(11)?,
    })
}

fn folder_row(r: &Row) -> rusqlite::Result<Folder> {
    Ok(Folder { id: r.get(0)?, space_id: r.get(1)?, parent_id: r.get(2)?, name: r.get(3)?, position: r.get(4)?, icon: r.get(5)?, live_source: r.get(6)? })
}

fn group_row(r: &Row) -> rusqlite::Result<Group> {
    Ok(Group { id: r.get(0)?, space_id: r.get(1)?, name: r.get(2)?, position: r.get(3)?, collapsed: r.get(4)?, color: r.get(5)?, icon: r.get(6)? })
}

fn bookmark_row(r: &Row) -> rusqlite::Result<Bookmark> {
    Ok(Bookmark { id: r.get(0)?, profile_id: r.get(1)?, parent_id: r.get(2)?, url: r.get(3)?, title: r.get(4)?, position: r.get(5)?, created_at: r.get(6)? })
}

fn tab_row(r: &Row) -> rusqlite::Result<Tab> {
    let kind: String = r.get(3)?;
    Ok(Tab {
        id: r.get(0)?,
        space_id: r.get(1)?,
        folder_id: r.get(2)?,
        kind: TabKind::parse(&kind).ok_or_else(|| invalid(3))?,
        url: r.get(4)?,
        title: r.get(5)?,
        position: r.get(6)?,
        last_active: r.get(7)?,
        group_id: r.get(8)?,
        pinned_url: r.get(9)?,
        custom_title: r.get(10)?,
        web_engine: r.get::<_, Option<String>>(11)?.and_then(|e| WebEngine::parse(&e)),
    })
}

fn check_ai_command(name: &str, template: &str) -> Result<String> {
    if name.trim().is_empty() || name.len() > MAX_AI_NAME || name.chars().any(|c| c.is_control() || crate::is_invisible(c)) || template.len() > MAX_AI_TEMPLATE
    {
        return Err(Error::Invalid("ai command"));
    }
    Ok(visible(template))
}

fn chat_turns(json: &str) -> Option<Vec<ChatTurn>> {
    let list = serde_json::from_str::<serde_json::Value>(json).ok()?;
    list.as_array()?
        .iter()
        .map(|t| {
            Some(ChatTurn {
                you: t.get("you")?.as_bool()?,
                text: t.get("text")?.as_str()?.to_owned(),
                by: t.get("by").and_then(|b| b.as_str()).map(str::to_owned),
                interrupted: t.get("interrupted")?.as_bool()?,
                command: t.get("command").and_then(serde_json::Value::as_bool).unwrap_or(true),
            })
        })
        .collect()
}

fn chat_sources(json: &str) -> Option<Vec<(String, usize)>> {
    let list = serde_json::from_str::<serde_json::Value>(json).ok()?;
    list.as_array()?.iter().map(|s| Some((s.get(0)?.as_str()?.to_owned(), usize::try_from(s.get(1)?.as_u64()?).ok()?))).collect()
}

/// `text` without invisible characters (`is_invisible`) or control characters other than line
/// breaks and tabs.
fn visible(text: &str) -> String {
    text.chars().filter(|c| !(c.is_control() && *c != '\n' && *c != '\t') && !crate::is_invisible(*c)).collect()
}

/// Whether `frame` (x, y, width, height) is finite, at least `MIN_EASEL_ITEM` wide and high and
/// inside `EASEL_CANVAS`.
fn easel_frame((x, y, w, h): (f32, f32, f32, f32)) -> bool {
    [x, y, w, h].iter().all(|v| v.is_finite())
        && x >= 0.
        && y >= 0.
        && w >= MIN_EASEL_ITEM
        && h >= MIN_EASEL_ITEM
        && x + w <= EASEL_CANVAS.0
        && y + h <= EASEL_CANVAS.1
}

fn clip_png(png: Option<&[u8]>) -> bool {
    png.is_some_and(|png| png.len() <= MAX_CLIP && png.starts_with(b"\x89PNG\r\n\x1a\n"))
}

fn clip_url(url: &str) -> bool {
    url.len() <= MAX_CLIP_URL && (url.starts_with("https://") || url.starts_with("http://")) && !url.chars().any(|c| c.is_whitespace() || c.is_control())
}

fn invalid(column: usize) -> rusqlite::Error {
    rusqlite::Error::InvalidColumnType(column, "enum".into(), rusqlite::types::Type::Text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn history_text_is_clipped_at_a_character_boundary() {
        assert_eq!(clip_history_text("short"), "short");
        let long = format!("{}é", "a".repeat(MAX_HISTORY_TEXT - 1));
        assert_eq!(clip_history_text(&long), "a".repeat(MAX_HISTORY_TEXT - 1));
        assert_eq!(clip_history_text(&"b".repeat(MAX_HISTORY_TEXT + 5)).len(), MAX_HISTORY_TEXT);
    }

    #[test]
    fn only_a_file_store_is_on_disk() {
        let dir = tempfile::tempdir().unwrap();
        assert!(Store::open(dir.path()).unwrap().on_disk());
        assert!(!Store::open_in_memory().unwrap().on_disk());
    }

    #[test]
    fn password_retirement_survives_reuse_and_restart() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path()).unwrap();
        let id = store.create_profile("A", "first", false).unwrap().id;
        store.bind_password_vault(id, "old-vault").unwrap();
        assert!(!store.export_profile(id).unwrap().contains("old-vault"));
        // Simulate an earlier client that only knows how to delete the profile row.
        store.conn.execute("DELETE FROM profiles WHERE id = ?1", [id]).unwrap();
        store.conn.execute("INSERT INTO profiles (id, name, data_store_uuid) VALUES (?1, 'B', 'second')", [id]).unwrap();
        assert_eq!(store.password_vault(id).unwrap(), None);
        store.bind_password_vault(id, "new-vault").unwrap();
        drop(store);

        let store = Store::open(dir.path()).unwrap();
        assert_eq!(store.retired_password_vaults().unwrap(), ["old-vault"]);
        store.forget_retired_password_vault("new-vault").unwrap();
        assert_eq!(store.password_vault(id).unwrap().as_deref(), Some("new-vault"));
        store.forget_retired_password_vault("old-vault").unwrap();
        assert!(store.retired_password_vaults().unwrap().is_empty());
    }

    #[test]
    fn profile_tables_cover_the_schema() {
        let store = Store::open_in_memory().unwrap();
        let mut stmt = store.conn.prepare("SELECT name FROM sqlite_master WHERE type = 'table'").unwrap();
        let tables: Vec<String> = stmt.query_map([], |r| r.get(0)).unwrap().collect::<rusqlite::Result<_>>().unwrap();
        let fts_shadow = |t: &str| t.starts_with("history_text_");
        let tables: Vec<String> = tables.into_iter().filter(|t| !PROFILE_NEUTRAL.contains(&t.as_str()) && !fts_shadow(t)).collect();
        for table in &tables {
            assert!(PROFILE_TABLES.iter().any(|(t, _)| t == table), "{table} is missing from PROFILE_TABLES");
        }
        assert_eq!(tables.len(), PROFILE_TABLES.len());
    }

    fn store_before(migration: &str) -> Store {
        let at = MIGRATIONS.iter().position(|m| m.contains(migration)).unwrap();
        let conn = Connection::open_in_memory().unwrap();
        conn.pragma_update(None, "foreign_keys", true).unwrap();
        for sql in &MIGRATIONS[..at] {
            conn.execute_batch(sql).unwrap();
        }
        conn.pragma_update(None, "user_version", at as i64).unwrap();
        Store { conn, settings_rev: Default::default(), chats_rev: Default::default(), history_revs: Default::default() }
    }

    #[test]
    fn the_liquid_glass_switch_becomes_the_glass_style() {
        let cases = [
            (Some("glass"), Some("on"), Some("glass")),
            (Some("glass"), Some("off"), Some("glass")),
            (Some("classic"), Some("on"), Some("glass")),
            (Some("classic"), Some("off"), Some("classic")),
            (None, Some("on"), Some("glass")),
            (None, Some("off"), Some("classic")),
            (Some("glass"), None, Some("glass")),
            (Some("classic"), None, Some("classic")),
            (None, None, None),
        ];
        for (design, liquid, expected) in cases {
            let mut s = store_before("'design.liquid'");
            for (key, value) in [("design", design), ("design.liquid", liquid)] {
                if let Some(value) = value {
                    s.conn.execute("INSERT INTO settings (key, value) VALUES (?1, ?2)", [key, value]).unwrap();
                }
            }
            s.migrate().unwrap();
            assert_eq!(s.setting("design").unwrap().as_deref(), expected, "{design:?} {liquid:?}");
            assert_eq!(s.setting("design.liquid").unwrap(), None);
        }
    }

    #[test]
    fn sync_ids_backfilled() {
        let mut s = store_before("CREATE TABLE sync_tombstones");
        s.conn
            .execute_batch(
                "INSERT INTO profiles (id, name, data_store_uuid) VALUES (1, 'P', 'u');
                 INSERT INTO spaces (id, profile_id, name, icon, position) VALUES (1, 1, 'A', '', 0), (2, 1, 'B', '', 1);",
            )
            .unwrap();
        s.migrate().unwrap();
        let ids: Vec<(String, i64)> = s
            .conn
            .prepare("SELECT sync_id, updated_at FROM spaces")
            .unwrap()
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap();
        assert!(ids.iter().all(|(id, at)| id.len() == 32 && *at > 0));
        assert_ne!(ids[0].0, ids[1].0);
    }

    #[test]
    fn count_many_matches_repeated_count() {
        let dump = |s: &Store| -> Vec<String> {
            let mut rows = Vec::new();
            for q in [
                "SELECT profile_id || ':' || https_upgrades FROM shield_stats",
                "SELECT counter || ':' || n FROM shield_daily",
                "SELECT host || ':' || n FROM shield_sites ORDER BY host",
            ] {
                let mut stmt = s.conn.prepare(q).unwrap();
                rows.extend(stmt.query_map([], |r| r.get::<_, String>(0)).unwrap().map(|r| r.unwrap()));
            }
            rows
        };
        let items = [(Some("a.test"), 2), (Some("b.test"), 3), (Some("a.test"), 1), (None, 4), (Some(""), 1)];
        let one = Store::open_in_memory().unwrap();
        let many = Store::open_in_memory().unwrap();
        for s in [&one, &many] {
            s.create_profile("P", "u1", false).unwrap();
        }
        for (host, n) in items {
            one.count(1, Counter::HttpsUpgrades, n, host).unwrap();
        }
        many.count_many(1, Counter::HttpsUpgrades, &items).unwrap();
        assert_eq!(dump(&one), dump(&many));
        assert!(dump(&many).contains(&"a.test:3".to_owned()));
    }

    #[test]
    fn shield_stats_count_survive_reopening_and_reset_with_the_profile() {
        let mut store = store_before("CREATE TABLE shield_stats");
        store
            .conn
            .execute_batch(
                "INSERT INTO profiles (id, name, data_store_uuid) VALUES (1, 'P', 'u1'), (2, 'Q', 'u2');
             INSERT INTO history (profile_id, url, title, visited_at) VALUES (1, 'https://a.test/', 'A', 1000);",
            )
            .unwrap();
        store.migrate().unwrap();
        let created = store.shield_stats(1).unwrap().created_at;
        assert!(created > 1_700_000_000_000, "imported history must not date the profile back");
        store.count(1, Counter::TrackingParams, 3, None).unwrap();
        store.count(1, Counter::TrackingParams, 2, None).unwrap();
        store.count(1, Counter::LocalBlocked, 1, None).unwrap();
        let stats = store.shield_stats(1).unwrap();
        assert_eq!((stats.tracking_params, stats.https_upgrades, stats.local_blocked), (5, 0, 1));
        assert!(stats.seed >= 0);
        assert_eq!(store.shield_stats(1).unwrap().seed, stats.seed);
        store.count(9, Counter::HttpsUpgrades, 1, None).unwrap();
        assert!(store.shield_stats(9).is_err());
        store.reset_profile(1, "S").unwrap();
        let after = store.shield_stats(1).unwrap();
        assert_eq!((after.created_at, after.tracking_params, after.local_blocked), (created, 0, 0));
        assert!(store.export_profile(2).unwrap().contains("shield_stats"));
        let made = store.create_profile("R", "u3", false).unwrap();
        assert!(store.shield_stats(made.id).unwrap().created_at > 1_700_000_000_000);
    }

    #[test]
    fn space_schedules_are_saved_and_checked() {
        let store = Store::open_in_memory().unwrap();
        let profile = store.create_profile("P", "u", false).unwrap();
        let space = store.create_space(profile.id, "Work", "").unwrap();
        assert_eq!(space.schedule, Schedule::default());
        let work = Schedule { days: 0b011_1110, start: 9, end: 17 };
        store.set_space_schedule(space.id, work).unwrap();
        assert_eq!(store.spaces(profile.id).unwrap()[0].schedule, work);
        assert!(store.set_space_schedule(space.id, Schedule { days: 0x80, ..work }).is_err());
        assert!(store.set_space_schedule(space.id, Schedule { end: 24, ..work }).is_err());
        let (weekday, hour) = store.local_time().unwrap();
        assert!(weekday < 7 && hour < 24);
    }

    #[test]
    fn a_space_theme_is_kept_and_cleared_with_its_theme() {
        let mut store = store_before("ADD COLUMN theme_id");
        store
            .conn
            .execute_batch(
                "INSERT INTO profiles (id, name, data_store_uuid) VALUES (1, 'P', 'uuid');
             INSERT INTO spaces (id, profile_id, name, icon, position) VALUES (1, 1, 'A', '', 0), (2, 1, 'B', '', 1);",
            )
            .unwrap();
        store.migrate().unwrap();
        assert!(store.spaces(1).unwrap().iter().all(|s| s.theme_id.is_none()), "old spaces show the chosen theme");
        store.set_space_theme(1, Some("theme:7")).unwrap();
        store.set_space_theme(2, Some("builtin:ember")).unwrap();
        assert_eq!(store.spaces(1).unwrap()[0].theme_id.as_deref(), Some("theme:7"));
        store.clear_space_theme("theme:7").unwrap();
        let themes: Vec<_> = store.spaces(1).unwrap().into_iter().map(|s| s.theme_id).collect();
        assert_eq!(themes, [None, Some("builtin:ember".to_owned())]);
        store.set_space_theme(2, None).unwrap();
        assert_eq!(store.spaces(1).unwrap()[1].theme_id, None);
    }

    #[test]
    fn a_cert_exception_is_one_per_host_and_port_and_goes_with_the_site_data() {
        let store = Store::open_in_memory().unwrap();
        let p = store.create_profile("P", "u", false).unwrap();
        store.set_cert_exception(p.id, "192.168.1.2", 8006, "aa").unwrap();
        store.set_cert_exception(p.id, "192.168.1.2", 8006, "bb").unwrap();
        store.set_cert_exception(p.id, "192.168.1.2", 443, "cc").unwrap();
        assert_eq!(store.cert_exceptions(p.id).unwrap(), [("192.168.1.2".into(), 443, "cc".into()), ("192.168.1.2".into(), 8006, "bb".into())]);
        store.delete_cert_exception(p.id, "192.168.1.2", 443).unwrap();
        assert_eq!(store.cert_exceptions(p.id).unwrap().len(), 1);
        store.forget_site_records(p.id, "192.168.1.2").unwrap();
        assert_eq!(store.cert_exceptions(p.id).unwrap().len(), 1, "forgetting history keeps a trusted certificate");
        store.delete_cert_exceptions_of(p.id, "192.168.1.2").unwrap();
        assert!(store.cert_exceptions(p.id).unwrap().is_empty());
        store.set_cert_exception(p.id, "a.test", 443, "aa").unwrap();
        store.clear_cert_exceptions(p.id).unwrap();
        assert!(store.cert_exceptions(p.id).unwrap().is_empty());
    }

    #[test]
    fn an_emptied_profile_keeps_only_its_row() {
        let store = Store::open_in_memory().unwrap();
        let p = store.create_profile("P", "u", true).unwrap();
        let space = store.create_space(p.id, "S", "").unwrap();
        store.create_tab(space.id, TabKind::Ephemeral, None, "https://a.test/", "").unwrap();
        store.set_site_zoom(p.id, "a.test", Some(1.5)).unwrap();
        store.add_history(p.id, "https://a.test/", "A", 1, false).unwrap();
        store.empty_profile(p.id).unwrap();
        assert!(store.profile(p.id).is_ok());
        let left: i64 = PROFILE_TABLES
            .iter()
            .skip(1)
            .map(|(t, f)| store.conn.query_row(&format!("SELECT COUNT(*) FROM {t} WHERE {f}"), [p.id], |r| r.get::<_, i64>(0)).unwrap())
            .sum();
        assert_eq!(left, 0);
    }

    #[test]
    fn themes_are_kept_replaced_capped_and_deleted() {
        let store = Store::open_in_memory().unwrap();
        assert!(store.themes().unwrap().is_empty());
        let mut t = InstalledTheme {
            source: "yours".into(),
            name: "Mine".into(),
            scheme: "light".into(),
            css: ":root {}".into(),
            installed_at: 5,
            ..Default::default()
        };
        t.id = store.put_theme(&t).unwrap();
        assert_eq!(store.theme(t.id).unwrap().as_ref(), Some(&t));
        t.css = ":root { --tarn-accent: #000; }".into();
        t.page_css = true;
        assert_eq!(store.put_theme(&t).unwrap(), t.id, "a set id replaces the row");
        assert_eq!(store.themes().unwrap(), [t.clone()]);
        assert!(store.put_theme(&InstalledTheme { css: "x".repeat(MAX_THEME_CSS + 1), ..t.clone() }).is_err());
        assert!(store.put_theme(&InstalledTheme { id: t.id + 9, ..t.clone() }).is_err(), "an unknown id is not inserted");
        store.delete_theme(t.id).unwrap();
        assert_eq!(store.theme(t.id).unwrap(), None);
    }

    #[test]
    fn effects_are_kept_replaced_capped_and_deleted() {
        let store = Store::open_in_memory().unwrap();
        assert!(store.effects().unwrap().is_empty());
        let mut e = InstalledEffect {
            source: "official:aurora".into(),
            name: "Aurora".into(),
            kind: "aurora".into(),
            css: ":root { --tarn-effect: aurora }".into(),
            installed_at: 5,
            updated_at: 5,
            ..Default::default()
        };
        e.id = store.put_effect(&e).unwrap();
        assert_eq!(store.effect(e.id).unwrap().as_ref(), Some(&e));
        e.version = "2".into();
        e.updated_at = 6;
        assert_eq!(store.put_effect(&e).unwrap(), e.id, "a set id replaces the row");
        assert_eq!(store.effects().unwrap(), [e.clone()]);
        assert!(store.put_effect(&InstalledEffect { css: "x".repeat(MAX_EFFECT_CSS + 1), ..e.clone() }).is_err());
        assert!(store.put_effect(&InstalledEffect { id: e.id + 9, ..e.clone() }).is_err(), "an unknown id is not inserted");
        store.delete_effect(e.id).unwrap();
        assert_eq!(store.effect(e.id).unwrap(), None);
    }

    #[test]
    fn backdrops_are_kept_replaced_capped_and_deleted() {
        let store = Store::open_in_memory().unwrap();
        assert!(store.backdrops().unwrap().is_empty());
        let mut b = InstalledBackdrop {
            source: "official:rain".into(),
            name: "Rain".into(),
            css: "@tarn-backdrop { name: Rain; }".into(),
            installed_at: 5,
            updated_at: 5,
            ..Default::default()
        };
        b.id = store.put_backdrop(&b).unwrap();
        assert_eq!(store.backdrop(b.id).unwrap().as_ref(), Some(&b));
        b.version = "2".into();
        b.updated_at = 6;
        assert_eq!(store.put_backdrop(&b).unwrap(), b.id, "a set id replaces the row");
        assert_eq!(store.backdrops().unwrap(), [b.clone()]);
        assert!(store.put_backdrop(&InstalledBackdrop { css: "x".repeat(MAX_BACKDROP_CSS), ..b.clone() }).is_ok(), "the limit itself is allowed");
        assert!(store.put_backdrop(&InstalledBackdrop { css: "x".repeat(MAX_BACKDROP_CSS + 1), ..b.clone() }).is_err());
        assert!(store.put_backdrop(&InstalledBackdrop { id: b.id + 9, ..b.clone() }).is_err(), "an unknown id is not inserted");
        store.delete_backdrop(b.id).unwrap();
        assert_eq!(store.backdrop(b.id).unwrap(), None);
    }

    #[test]
    fn settings_are_listed_by_literal_prefix() {
        let store = Store::open_in_memory().unwrap();
        for (key, value) in [("keymap.tarn::NewTab", "alt-cmd-k"), ("keymap_x", "no"), ("keymap%", "no"), ("other", "no")] {
            store.set_setting(key, value).unwrap();
        }
        assert_eq!(store.settings_with_prefix("keymap.").unwrap(), vec![("keymap.tarn::NewTab".to_owned(), "alt-cmd-k".to_owned())]);
    }

    #[test]
    fn web_engine_rejects_unknown_values_and_old_databases_migrate() {
        let mut store = store_before("ADD COLUMN web_engine");
        store
            .conn
            .execute_batch(
                "INSERT INTO profiles (id, name, data_store_uuid) VALUES (1, 'P', 'uuid');
             INSERT INTO spaces (id, profile_id, name, icon, position) VALUES (1, 1, 'S', '', 0);
             INSERT INTO tabs (id, space_id, kind, url, title, position) VALUES (1, 1, 'ephemeral', 'https://a.test/', 'A', 0);",
            )
            .unwrap();
        store.migrate().unwrap();
        assert_eq!(store.tab(1).unwrap().web_engine, None);
        assert!(store.conn.execute("UPDATE tabs SET web_engine = 'gecko' WHERE id = 1", []).is_err());
    }

    #[test]
    fn tabs_from_before_page_seen_count_as_seen() {
        let mut store = store_before("ADD COLUMN page_seen");
        store
            .conn
            .execute_batch(
                "INSERT INTO profiles (id, name, data_store_uuid) VALUES (1, 'P', 'uuid');
             INSERT INTO spaces (id, profile_id, name, icon, position) VALUES (1, 1, 'S', '', 0);
             INSERT INTO tabs (id, space_id, kind, url, title, position) VALUES (1, 1, 'ephemeral', 'https://a.test/', 'A', 0);",
            )
            .unwrap();
        store.migrate().unwrap();
        assert!(!store.mark_tab_page_seen(1).unwrap());
        let new = store.create_tab(1, TabKind::Ephemeral, None, "https://b.test/", "").unwrap();
        assert!(store.mark_tab_page_seen(new.id).unwrap());
        assert!(!store.mark_tab_page_seen(new.id).unwrap());
    }

    #[test]
    fn a_tab_not_known_to_be_the_users_own_counts_as_a_links_until_it_shows_a_page() {
        let mut store = store_before("ADD COLUMN opened_by_link");
        let row = |id: i64, seen: bool| {
            format!(
                "INSERT INTO tabs (id, space_id, kind, url, title, position, page_seen) VALUES ({id}, 1, 'ephemeral', 'https://a.test/', 'A', {id}, {seen});"
            )
        };
        let old = "INSERT INTO profiles (id, name, data_store_uuid) VALUES (1, 'P', 'uuid');
             INSERT INTO spaces (id, profile_id, name, icon, position) VALUES (1, 1, 'S', '', 0);";
        store.conn.execute_batch(&[old, &row(1, true), &row(2, false)].concat()).unwrap();
        store.migrate().unwrap();
        assert_eq!(store.tabs(1).unwrap().len(), 2, "an older database keeps its tabs");
        store.conn.execute_batch(&row(3, false)).unwrap();
        assert_eq!([1, 2, 3].map(|id| store.opened_by_link(id).unwrap()), [false, true, true], "a version without the mark wrote the third");
        for link in [false, true] {
            store.set_opened_by_link(3, link).unwrap();
            store.set_opened_by_app(3).unwrap();
            assert!(store.opened_by_link(3).unwrap() && store.opened_by_app(3).unwrap(), "a link to all that ask only that");
            store.set_opened_by_link(3, link).unwrap();
            assert_eq!((store.opened_by_link(3).unwrap(), store.opened_by_app(3).unwrap()), (link, false));
        }
        store.mark_tab_page_seen(2).unwrap();
        store.mark_tab_page_seen(3).unwrap();
        assert_eq!([2, 3].map(|id| store.opened_by_link(id).unwrap()), [false, true], "what is known stays");
    }

    #[test]
    fn a_version_without_the_link_mark_reads_and_writes_tabs_and_leaves_the_mark() {
        let at = MIGRATIONS.iter().position(|m| m.contains("ADD COLUMN opened_by_link")).unwrap();
        let dir = tempfile::tempdir().unwrap();
        let (tab, space) = {
            let store = Store::open(dir.path()).unwrap();
            let profile = store.create_profile("P", "u", false).unwrap().id;
            let space = store.create_space(profile, "S", "").unwrap().id;
            let tab = store.create_tab(space, TabKind::Ephemeral, None, "https://a.test/", "A").unwrap().id;
            store.set_opened_by_link(tab, true).unwrap();
            (tab, space)
        };
        let conn = Connection::open(dir.path().join("tarn.db")).unwrap();
        let version: i64 = conn.pragma_query_value(None, "user_version", |r| r.get(0)).unwrap();
        assert_eq!(MIGRATIONS[..at].iter().skip(version as usize).count(), 0, "it changes nothing when it opens the database");

        // None of these name the column, as in the versions before it.
        let older = Store { conn, settings_rev: Default::default(), chats_rev: Default::default(), history_revs: Default::default() };
        assert_eq!(older.tab(tab).unwrap().url, "https://a.test/");
        older.update_tab_page(tab, "https://b.test/", "B").unwrap();
        older.move_tab(tab, TabKind::Pinned, None, 0).unwrap();
        older.set_interaction_state(tab, Some(b"state")).unwrap();
        let made = older.create_tab(space, TabKind::Ephemeral, None, "https://c.test/", "C").unwrap().id;
        drop(older);

        let store = Store::open(dir.path()).unwrap();
        let moved = store.tab(tab).unwrap();
        assert_eq!((moved.url.as_str(), moved.title.as_str(), moved.kind), ("https://b.test/", "B", TabKind::Pinned));
        let mark = |id| store.conn.query_row("SELECT opened_by_link FROM tabs WHERE id = ?1", [id], |r| r.get::<_, Option<bool>>(0)).unwrap();
        assert_eq!([tab, made].map(mark), [Some(true), None], "kept, and not known for the tab it made");
    }

    #[test]
    fn space_rules_are_validated_replaced_and_go_with_their_space() {
        let mut store = store_before("CREATE TABLE space_rules");
        store
            .conn
            .execute_batch(
                "INSERT INTO profiles (id, name, data_store_uuid) VALUES (1, 'P', 'uuid');
             INSERT INTO spaces (id, profile_id, name, icon, position) VALUES (1, 1, 'A', '', 0), (2, 1, 'B', '', 1);",
            )
            .unwrap();
        store.migrate().unwrap();
        for bad in ["", "*", "*.", "a*.com", "*.*.com", "a..com", ".a.com", "a.com/", "a.com:80", "https://a.com"] {
            assert!(store.set_space_rule(bad, 1).is_err(), "{bad}");
        }
        store.set_space_rule("GitHub.com", 1).unwrap();
        store.set_space_rule("*.example.com", 1).unwrap();
        store.set_space_rule("github.com", 2).unwrap();
        let rules: Vec<(String, Id)> = store.space_rules().unwrap().into_iter().map(|r| (r.host_pattern, r.space_id)).collect();
        assert_eq!(rules, [("*.example.com".to_owned(), 1), ("github.com".to_owned(), 2)]);
        store.delete_space(1).unwrap();
        let rule = store.space_rules().unwrap().remove(0);
        assert_eq!(rule.host_pattern, "github.com");
        store.delete_space_rule(rule.id).unwrap();
        assert!(store.space_rules().unwrap().is_empty());
    }

    #[test]
    fn enabled_extensions_move_from_settings_into_rows_with_every_site_granted() {
        let mut store = store_before("ADD COLUMN install_id");
        store
            .conn
            .execute_batch(
                "INSERT INTO profiles (id, name, data_store_uuid) VALUES (1, 'P', 'u1'), (2, 'Q', 'u2');
             INSERT INTO settings (key, value) VALUES ('extensions.1', '/A/a.appex' || char(10) || '/B/b.appex'),
                 ('extensions.2', ''), ('extensions.9', '/C/c.appex'), ('filter_updates', 'off');",
            )
            .unwrap();
        store.migrate().unwrap();
        let rows = store.extensions(1).unwrap();
        assert_eq!(rows.iter().map(|e| e.path.as_str()).collect::<Vec<_>>(), ["/A/a.appex", "/B/b.appex"]);
        assert!(rows.iter().all(|e| e.enabled && e.all_sites && e.source == "appex" && e.install_id.len() == 32));
        assert_ne!(rows[0].install_id, rows[1].install_id);
        assert!(store.extensions(2).unwrap().is_empty());
        assert_eq!(store.setting("extensions.1").unwrap(), None);
        assert_eq!(store.setting("filter_updates").unwrap().as_deref(), Some("off"));
        assert_eq!(store.setting("extension_all_sites_notice").unwrap().as_deref(), Some("1"));
        assert_eq!(store.extension_paths().unwrap().len(), 2);
    }

    #[test]
    fn extensions_installed_before_the_runtime_column_keep_their_engine() {
        let mut store = store_before("ADD COLUMN tarn_runtime");
        store
            .conn
            .execute_batch(
                "INSERT INTO profiles (id, name, data_store_uuid) VALUES (1, 'P', 'u1');
             INSERT INTO extensions (profile_id, name, version, sha256, enabled, install_id, source, path) VALUES (1, 'E', '1', '', 1, 'i1', 'file', '/x');",
            )
            .unwrap();
        store.migrate().unwrap();
        assert!(!store.extensions(1).unwrap()[0].tarn_runtime);
    }

    #[test]
    fn extension_rows_and_host_decisions_go_with_remove_and_hosts_alone_with_reset() {
        let store = Store::open_in_memory().unwrap();
        let p = store.create_profile("P", "uuid", false).unwrap();
        let mut e =
            InstalledExtension { profile_id: p.id, install_id: "i1".into(), source: "file".into(), path: "/x/1".into(), enabled: true, ..Default::default() };
        store.put_extension(&e).unwrap();
        e.path = "/x/2".into();
        e.tarn_runtime = true;
        e.api_switches = "scripting=off".into();
        store.put_extension(&e).unwrap();
        assert_eq!(store.extensions(p.id).unwrap(), [e.clone()]);
        store.set_extension_host(p.id, "i1", "a.test", true).unwrap();
        store.set_extension_host(p.id, "i1", "b.test", false).unwrap();
        store.retain_extension_hosts(p.id, "i1", |h| h != "b.test").unwrap();
        assert_eq!(store.extension_hosts(p.id, "i1").unwrap(), [("a.test".to_owned(), true)]);
        store.set_extension_page_origin(p.id, "i1", "https://vault.test:443", true).unwrap();
        assert!(store.set_extension_page_origin(p.id, "i1", "*", true).unwrap());
        assert!(!store.set_extension_page_origin(p.id, "i1", "*", true).unwrap(), "already granted");
        assert!(store.set_extension_page_origin(p.id, "i1", "*", false).unwrap());
        assert!(!store.set_extension_page_origin(p.id, "i1", "*", false).unwrap(), "already gone");
        store.set_extension_page_origin(p.id, "i1", "https://gone.test", true).unwrap();
        store.retain_extension_page_origins(p.id, "i1", |o| o != "https://gone.test").unwrap();
        assert_eq!(store.extension_page_origins(p.id, "i1").unwrap(), ["https://vault.test:443"]);
        assert!(store.extension_page_origins(p.id, "i2").unwrap().is_empty());
        store.reset_profile(p.id, "S").unwrap();
        assert!(store.extension_hosts(p.id, "i1").unwrap().is_empty());
        assert!(store.extension_page_origins(p.id, "i1").unwrap().is_empty());
        assert_eq!(store.extensions(p.id).unwrap().len(), 1);
        store.set_extension_host(p.id, "i1", "a.test", true).unwrap();
        store.set_extension_page_origin(p.id, "i1", "https://vault.test:443", true).unwrap();
        store.change_extension_storage(p.id, "i1", &[("k".into(), Some("1".into())), ("j".into(), Some("[2]".into()))]).unwrap();
        store.change_extension_storage(p.id, "i1", &[("j".into(), None)]).unwrap();
        assert_eq!(store.extension_storage(p.id, "i1").unwrap(), [("k".to_owned(), "1".to_owned())]);
        store.delete_extension(p.id, "i1").unwrap();
        assert!(store.extension_storage(p.id, "i1").unwrap().is_empty());
        assert!(store.extensions(p.id).unwrap().is_empty());
        assert!(store.extension_hosts(p.id, "i1").unwrap().is_empty());
        assert!(store.extension_page_origins(p.id, "i1").unwrap().is_empty());
    }

    #[test]
    fn removing_an_install_removes_its_sync_area() {
        let store = Store::open_in_memory().unwrap();
        let p = store.create_profile("P", "uuid", false).unwrap();
        let e = InstalledExtension { profile_id: p.id, install_id: "i1".into(), source: "file".into(), path: "/x".into(), enabled: true, ..Default::default() };
        store.put_extension(&e).unwrap();
        let item = [("k".to_owned(), Some("1".to_owned()))];
        for key in ["i1", "i1#sync", "i1#rules", "i2#sync"] {
            store.change_extension_storage(p.id, key, &item).unwrap();
        }
        store.delete_extension(p.id, "i1").unwrap();
        assert!(store.extension_storage(p.id, "i1").unwrap().is_empty());
        assert!(store.extension_storage(p.id, "i1#sync").unwrap().is_empty());
        assert!(store.extension_storage(p.id, "i1#rules").unwrap().is_empty());
        assert_eq!(store.extension_storage(p.id, "i2#sync").unwrap().len(), 1);
    }

    #[test]
    fn tab_ids_lists_stored_tabs_only() {
        let store = Store::open_in_memory().unwrap();
        let p = store.create_profile("P", "uuid", false).unwrap();
        let space = store.create_space(p.id, "S", "").unwrap();
        let kept = store.create_tab(space.id, TabKind::Ephemeral, None, "https://a.test/", "A").unwrap();
        let gone = store.create_tab(space.id, TabKind::Pinned, None, "https://b.test/", "B").unwrap();
        store.delete_tab(gone.id).unwrap();
        assert_eq!(store.tab_ids().unwrap(), HashSet::from([kept.id]));
    }

    #[test]
    fn windows_round_trip_lose_deleted_references_and_reject_unknown_engines() {
        let store = Store::open_in_memory().unwrap();
        let p = store.create_profile("P", "uuid", false).unwrap();
        let space = store.create_space(p.id, "S", "").unwrap();
        let tab = store.create_tab(space.id, TabKind::Ephemeral, None, "https://a.test/", "A").unwrap();
        let blank = SavedWindow { x: 10., y: 20., width: 800., height: 600., ..Default::default() };
        let first = store.create_window(&blank).unwrap();
        let mut second = store.create_window(&SavedWindow { web_engine: Some(WebEngine::Chromium), ..blank.clone() }).unwrap();
        assert_eq!((first.position, second.position), (0, 1));
        second = SavedWindow { x: -5.5, width: 1024., space_id: Some(space.id), active_tab_id: Some(tab.id), ..second };
        store.update_window(&second).unwrap();
        assert_eq!(store.windows().unwrap(), [first.clone(), second.clone()]);
        store.delete_tab(tab.id).unwrap();
        assert_eq!(store.windows().unwrap()[1].active_tab_id, None);
        store.delete_profile(p.id).unwrap();
        assert_eq!(store.windows().unwrap()[1], SavedWindow { space_id: None, active_tab_id: None, ..second });
        store.delete_window(first.id).unwrap();
        assert_eq!(store.windows().unwrap().len(), 1);
        assert!(store.conn.execute("UPDATE windows SET web_engine = 'gecko'", []).is_err());
    }

    #[test]
    fn temporary_spaces_are_unlisted_and_go_without_a_window() {
        let store = Store::open_in_memory().unwrap();
        let p = store.create_profile("P", "uuid", false).unwrap();
        let space = store.create_space(p.id, "S", "").unwrap();
        let (shown, orphan) = (store.create_temporary_space(p.id, "T", None).unwrap(), store.create_temporary_space(p.id, "T", None).unwrap());
        assert_eq!(store.spaces(p.id).unwrap(), std::slice::from_ref(&space));
        assert_eq!(store.every_space(p.id).unwrap().len(), 3);
        assert_eq!(store.temporary_space(shown.id).unwrap().profile_id, p.id);
        assert!(store.temporary_space(space.id).is_err(), "a listed space is not temporary");
        store.create_window(&SavedWindow { space_id: Some(shown.id), ..Default::default() }).unwrap();
        store.settle_temporary_spaces().unwrap();
        assert!(store.temporary_space(shown.id).is_ok() && store.temporary_space(orphan.id).is_err());
        assert_eq!(store.spaces(p.id).unwrap(), [space]);
    }

    #[test]
    fn a_temporary_space_with_tabs_gets_a_window_again_unless_it_ends_with_its_own() {
        let store = Store::open_in_memory().unwrap();
        let p = store.create_profile("P", "uuid", false).unwrap();
        let filled = |name| {
            let space = store.create_temporary_space(p.id, name, None).unwrap().id;
            (space, store.create_tab(space, TabKind::Ephemeral, None, "https://a.test/", "A").unwrap().id)
        };
        let first = store.create_window(&SavedWindow::default()).unwrap();
        let (one, two, agent, mini) = (filled("Temporary"), filled("Trip"), filled(AGENT_SPACE), filled(MINI_SPACE));
        for _ in 0..2 {
            store.settle_temporary_spaces().unwrap();
            let windows = store.windows().unwrap();
            assert_eq!(windows[0], first);
            let places: Vec<_> = windows[1..].iter().map(|w| (w.space_id, w.active_tab_id, w.position)).collect();
            assert_eq!(places, [(Some(one.0), Some(one.1), 1), (Some(two.0), Some(two.1), 2)]);
        }
        for (space, tab) in [agent, mini] {
            assert!(store.temporary_space(space).is_err() && store.tab(tab).is_err());
        }
    }

    #[test]
    fn a_space_of_the_users_named_like_one_that_ends_with_its_window_is_never_deleted() {
        let store = Store::open_in_memory().unwrap();
        let p = store.create_profile("P", "uuid", false).unwrap();
        let mut tabs = Vec::new();
        for name in [AGENT_SPACE, MINI_SPACE] {
            let (listed, shown) = (store.create_space(p.id, name, "").unwrap(), store.create_temporary_space(p.id, "Temporary", None).unwrap());
            store.rename_space(shown.id, name).unwrap();
            store.create_window(&SavedWindow { space_id: Some(shown.id), ..Default::default() }).unwrap();
            tabs.extend([listed, shown].map(|s| store.create_tab(s.id, TabKind::Ephemeral, None, "https://a.test/", "A").unwrap().id));
        }
        let before = (store.every_space(p.id).unwrap(), store.windows().unwrap());
        store.settle_temporary_spaces().unwrap();
        assert_eq!((store.every_space(p.id).unwrap(), store.windows().unwrap()), before);
        assert_eq!(store.tab_ids().unwrap(), tabs.into_iter().collect());
    }

    #[test]
    fn a_space_s_store_is_retired_with_the_last_space_that_names_it() {
        let store = Store::open_in_memory().unwrap();
        let p = store.create_profile("P", "uuid", false).unwrap();
        let retired = || store.setting("retired_stores").unwrap().unwrap_or_default().lines().map(str::to_owned).collect::<Vec<_>>();
        let (a, b, c) = (store.create_space(p.id, "A", "").unwrap(), store.create_space(p.id, "B", "").unwrap(), store.create_space(p.id, "C", "").unwrap());
        assert!(a.data_store_uuid.is_none() && store.space_stores(p.id).unwrap().is_empty(), "off by default");
        for (space, id) in [(&a, "sa"), (&b, "sb"), (&c, "sc")] {
            store.set_space_store(space.id, id).unwrap();
        }
        let torn = store.create_temporary_space(p.id, "T", Some("sa")).unwrap();
        assert_eq!(torn.data_store_uuid.as_deref(), Some("sa"));
        assert_eq!(store.space_stores(p.id).unwrap(), ["sa", "sb", "sc"]);
        assert!(store.export_profile(p.id).unwrap().contains("\"data_store_uuid\": \"sb\""));
        store.delete_space(a.id).unwrap();
        assert!(retired().is_empty(), "the torn-off space still uses it");
        store.settle_temporary_spaces().unwrap();
        assert_eq!(retired(), ["sa"]);
        store.set_space_store(b.id, "sb").unwrap();
        assert_eq!(retired(), ["sa"], "an unchanged store stays");
        let torn = store.create_temporary_space(p.id, "T", Some("sb")).unwrap();
        let tab = store.create_tab(torn.id, TabKind::Ephemeral, None, "https://a.test/", "").unwrap();
        store.set_interaction_state(tab.id, Some(b"state")).unwrap();
        store.clear_space_store("sb").unwrap();
        assert!(store.temporary_space(torn.id).unwrap().data_store_uuid.is_none());
        let state = || store.interaction_state(tab.id).unwrap();
        assert!(state().is_none(), "its page state goes with the store");
        store.set_interaction_state(tab.id, Some(b"state")).unwrap();
        store.move_tab_to_space(tab.id, b.id).unwrap();
        assert!(state().is_some(), "both use the profile's store now");
        store.move_tab_to_space(tab.id, c.id).unwrap();
        assert!(state().is_none(), "nor into another store");
        assert_eq!(retired(), ["sa", "sb"], "listed once");
        store.delete_profile(p.id).unwrap();
        assert_eq!(retired(), ["sa", "sb", "sc"], "a cascade retires it too");
    }

    #[test]
    fn a_hidden_space_stays_listed_and_can_be_shown_again() {
        let store = Store::open_in_memory().unwrap();
        let p = store.create_profile("P", "uuid", false).unwrap();
        let space = store.create_space(p.id, "S", "").unwrap();
        assert!(!space.hidden);
        store.set_space_hidden(space.id, true).unwrap();
        assert!(store.spaces(p.id).unwrap()[0].hidden, "still listed, marked hidden");
        store.set_space_hidden(space.id, false).unwrap();
        assert!(!store.spaces(p.id).unwrap()[0].hidden);
    }

    #[test]
    fn of_two_visits_at_the_same_time_the_later_one_names_the_page() {
        let s = Store::open_in_memory().unwrap();
        let p = s.create_profile("P", "u", false).unwrap().id;
        for url in ["https://a.test/", "https://b.test/"] {
            s.add_history(p, url, "Old", 1000, false).unwrap();
            let later = s.add_history(p, url, "Old", 1000, true).unwrap();
            s.retitle_visit(p, later, url, "New").unwrap();
        }
        let named: Vec<_> = s.history(p, 10).unwrap().into_iter().map(|h| (h.title, h.visits, h.typed)).collect();
        assert_eq!(named, [("New".to_owned(), 2, 1), ("New".to_owned(), 2, 1)]);
    }

    #[test]
    fn a_title_in_a_long_history_is_found_by_its_address() {
        let store = Store::open_in_memory().unwrap();
        let mut plan = store.conn.prepare(&format!("EXPLAIN QUERY PLAN {HISTORY}")).unwrap();
        let steps: Vec<String> = plan.query_map(params![1, 10, 500], |r| r.get(3)).unwrap().collect::<rusqlite::Result<_>>().unwrap();
        assert!(steps.iter().any(|step| step.contains("history_profile_url (profile_id=? AND url=?)")), "{steps:?}");
    }

    #[test]
    fn history_is_deleted_by_address_or_since_a_time() {
        let store = Store::open_in_memory().unwrap();
        let p = store.create_profile("P", "u1", false).unwrap().id;
        let other = store.create_profile("Q", "u2", false).unwrap().id;
        for (url, at) in [("https://a.test/", 10), ("https://b.test/", 20), ("https://a.test/", 30)] {
            store.add_history(p, url, "", at, false).unwrap();
        }
        store.add_history(other, "https://a.test/", "", 40, false).unwrap();
        let urls = |profile| store.history(profile, 10).unwrap().into_iter().map(|h| h.url).collect::<Vec<_>>();
        store.delete_history_since(p, 20).unwrap();
        assert_eq!(urls(p), ["https://a.test/"]);
        store.delete_history_url(p, "https://a.test/").unwrap();
        assert!(urls(p).is_empty());
        assert_eq!(urls(other), ["https://a.test/"], "another profile's history stays");
        let before = store.settings_changes();
        store.add_history(p, "https://b.test/", "", 50, false).unwrap();
        assert_eq!(store.settings_changes(), before, "a visit is not a settings change");
        store.set_setting("k", "v").unwrap();
        assert!(store.settings_changes() > before);
        let day = store.local_day_start(1_000_000_000_000).unwrap();
        assert!(day <= 1_000_000_000_000 && 1_000_000_000_000 - day < 86_400_000);
        assert_eq!(store.local_day_start(day).unwrap(), day);
        let noon = day + 12 * 3_600_000;
        assert_eq!(store.local_date(day).unwrap(), store.local_date(noon).unwrap(), "local midnight and noon share a date");
        assert_ne!(store.local_date(day - 1).unwrap(), store.local_date(day).unwrap());
    }

    #[test]
    fn shield_sites_rank_hosts_and_go_with_history() {
        let store = Store::open_in_memory().unwrap();
        let p = store.create_profile("P", "u1", false).unwrap().id;
        store.count(p, Counter::HttpsUpgrades, 1, Some("a.test")).unwrap();
        store.count(p, Counter::LocalBlocked, 1, Some("b.test")).unwrap();
        store.count(p, Counter::TrackingParams, 3, Some("b.test")).unwrap();
        store.count(p, Counter::TrackingParams, 1, Some("")).unwrap();
        assert_eq!(store.shield_sites(p, 5).unwrap(), [("b.test".to_owned(), 4), ("a.test".to_owned(), 1)]);
        assert_eq!(store.shield_sites(p, 1).unwrap().len(), 1);
        assert_eq!((store.shield_site_total(p, "b.test").unwrap(), store.shield_site_total(p, "c.test").unwrap()), (4, 0));
        assert_eq!(store.shield_site_total(p + 1, "b.test").unwrap(), 0, "another profile's sites stay apart");
        for i in 0..MAX_SHIELD_SITES + 5 {
            store.count(p, Counter::HttpsUpgrades, 1, Some(&format!("h{i}.test"))).unwrap();
        }
        assert_eq!(store.shield_sites(p, 1000).unwrap().len() as i64, MAX_SHIELD_SITES);
        assert_eq!(store.shield_sites(p, 1).unwrap()[0], ("b.test".to_owned(), 4), "the busiest stay");
        store.clear_history(p).unwrap();
        assert!(store.shield_sites(p, 5).unwrap().is_empty());
        assert_eq!(store.shield_stats(p).unwrap().tracking_params, 4);
    }

    #[test]
    fn shield_week_buckets_counts_per_day_and_profile() {
        let store = Store::open_in_memory().unwrap();
        let p = store.create_profile("P", "u1", false).unwrap().id;
        let other = store.create_profile("Q", "u2", false).unwrap().id;
        let day = |offset: i64| -> String { store.conn.query_row("SELECT date('now', 'localtime', ?1)", [format!("{offset} days")], |r| r.get(0)).unwrap() };
        store
            .conn
            .execute_batch(&format!(
                "INSERT INTO shield_daily VALUES ({p}, '{}', 'tracking_params', 4), ({p}, '{}', 'local_blocked', 2), ({p}, '{}', 'https_upgrades', 9);",
                day(-2),
                day(-6),
                day(-7),
            ))
            .unwrap();
        store.count(p, Counter::TrackingParams, 3, None).unwrap();
        store.count(p, Counter::TrackingParams, 2, None).unwrap();
        store.count(p, Counter::HttpsUpgrades, 1, None).unwrap();
        store.count(p, Counter::ListedStopped, 1, Some("a.test")).unwrap();
        store.count(p, Counter::PopupsBlocked, 2, Some("a.test")).unwrap();
        store.count(p, Counter::ChromiumRequests, 7, Some("b.test")).unwrap();
        store.count(other, Counter::HttpsUpgrades, 50, None).unwrap();
        store.count(9, Counter::HttpsUpgrades, 1, None).unwrap();

        let week = store.shield_week(p).unwrap();
        assert_eq!(week.iter().map(|d| d.day.clone()).collect::<Vec<_>>(), (-6..=0).map(day).collect::<Vec<_>>());
        let today =
            ShieldDay { day: day(0), tracking_params: 5, https_upgrades: 1, local_blocked: 0, listed_stopped: 1, popups_blocked: 2, chromium_requests: 7 };
        assert_eq!(week[6], today);
        assert_eq!(store.shield_sites(p, 5).unwrap(), [("b.test".to_owned(), 7), ("a.test".to_owned(), 3)]);
        assert_eq!(week[4].tracking_params, 4);
        assert_eq!(week[0].local_blocked, 2);
        assert_eq!(week.iter().map(|d| d.https_upgrades).sum::<i64>(), 1, "older buckets are dropped");
        let older: i64 = store.conn.query_row("SELECT COUNT(*) FROM shield_daily WHERE day < ?1", [day(-6)], |r| r.get(0)).unwrap();
        assert_eq!(older, 0);
        assert_eq!(store.shield_stats(p).unwrap().tracking_params, 5);
        assert_eq!(store.shield_week(other).unwrap()[6].https_upgrades, 50);
        store.reset_profile(p, "S").unwrap();
        assert!(store.shield_week(p).unwrap().iter().all(|d| *d == ShieldDay { day: d.day.clone(), ..ShieldDay::default() }));
    }

    #[test]
    fn stored_icons_age_from_the_migration_and_renew_when_set() {
        let mut store = store_before("ADD COLUMN updated_at");
        store
            .conn
            .execute_batch(
                "INSERT INTO profiles (id, name, data_store_uuid) VALUES (1, 'P', 'u1');
             INSERT INTO favicons (profile_id, host, png) VALUES (1, 'old.test', x'00'), (1, 'new.test', x'00');",
            )
            .unwrap();
        let before = now_ms() - 1000;
        store.migrate().unwrap();
        assert!(store.stale_favicons(1, before).unwrap().is_empty());
        let later = now_ms() + 1;
        let mut stale = store.stale_favicons(1, later).unwrap();
        stale.sort();
        assert_eq!(stale, ["new.test", "old.test"]);
        store.conn.execute("UPDATE favicons SET updated_at = 0", []).unwrap();
        store.set_favicon(1, "new.test", b"png").unwrap();
        assert_eq!(store.favicon(1, "new.test").unwrap().as_deref(), Some(b"png".as_slice()));
        assert!(store.favicon(1, "none.test").unwrap().is_none() && store.favicon(2, "new.test").unwrap().is_none());
        assert_eq!(store.favicon_hosts(1).unwrap(), ["new.test", "old.test"].map(String::from).into());
        assert_eq!(store.stale_favicons(1, before).unwrap(), ["old.test"]);
        assert!(store.stale_favicons(2, later).unwrap().is_empty());
        store.seed_favicon(1, "new.test", b"seed").unwrap();
        store.seed_favicon(1, "seeded.test", b"seed").unwrap();
        assert!(store.favicons(1).unwrap().contains(&("new.test".into(), b"png".to_vec())), "a stored icon is kept");
        assert!(store.stale_favicons(1, before).unwrap().contains(&"seeded.test".to_owned()), "a seed is replaced on the first visit");
    }

    #[test]
    fn the_first_profile_comes_with_its_space_and_settings_or_not_at_all() {
        let store = Store::open_in_memory().unwrap();
        let p = store.create_first_profile("P", "u1", "Home", &[("a", "1")]).unwrap();
        assert_eq!(store.spaces(p.id).unwrap().len(), 1);
        assert_eq!(store.setting("a").unwrap().as_deref(), Some("1"));
        let store = Store::open_in_memory().unwrap();
        store.conn.execute_batch("CREATE TRIGGER fail BEFORE INSERT ON settings WHEN NEW.key = 'fail' BEGIN SELECT RAISE(ABORT, 'x'); END;").unwrap();
        assert!(store.create_first_profile("P", "u1", "Home", &[("ok", "1"), ("fail", "1")]).is_err());
        assert!(store.profiles().unwrap().is_empty() && store.setting("ok").unwrap().is_none(), "a failed step leaves nothing behind");
    }

    #[test]
    fn snapshots_are_per_profile_and_go_with_the_profile_and_its_reset() {
        let mut store = store_before("CREATE TABLE snapshots");
        store.conn.execute_batch("INSERT INTO profiles (id, name, data_store_uuid) VALUES (1, 'P', 'u1'), (2, 'Q', 'u2');").unwrap();
        store.migrate().unwrap();
        let first = store.create_snapshot(1, "A", 10, b"{}").unwrap();
        let second = store.create_snapshot(1, "B", 20, b"[]").unwrap();
        let other = store.create_snapshot(2, "C", 30, b"x").unwrap();
        assert_eq!(store.snapshots(1).unwrap(), [second.clone(), first.clone()]);
        assert_eq!(store.snapshot_data(1, first.id).unwrap(), b"{}");
        assert!(store.snapshot_data(1, other.id).is_err(), "another profile's snapshot stays out of reach");
        store.rename_snapshot(2, first.id, "Taken").unwrap();
        store.delete_snapshot(2, second.id).unwrap();
        store.rename_snapshot(1, first.id, "Renamed").unwrap();
        assert_eq!(store.snapshots(1).unwrap().iter().map(|s| s.name.as_str()).collect::<Vec<_>>(), ["B", "Renamed"]);
        assert!(store.export_profile(1).unwrap().contains("\"snapshots\""));
        store.reset_profile(1, "S").unwrap();
        assert!(store.snapshots(1).unwrap().is_empty());
        store.delete_profile(2).unwrap();
        assert_eq!(store.conn.query_row("SELECT COUNT(*) FROM snapshots", [], |r| r.get::<_, i64>(0)).unwrap(), 0);
    }

    #[test]
    fn feature_hints_count_per_profile_and_go_with_the_profile_and_its_reset() {
        let mut store = store_before("CREATE TABLE feature_hints");
        store.conn.execute_batch("INSERT INTO profiles (id, name, data_store_uuid, created_at) VALUES (1, 'P', 'u1', 5), (2, 'Q', 'u2', 6);").unwrap();
        store.migrate().unwrap();
        assert_eq!(store.hint_counts(1, "Copy Link").unwrap(), (5, None, 0));
        store.count_hint(1, "Copy Link", 10).unwrap();
        store.count_hint(1, "Copy Link", 20).unwrap();
        store.count_hint(1, "Reader", 15).unwrap();
        assert_eq!(store.hint_counts(1, "Copy Link").unwrap(), (5, Some(20), 2));
        assert_eq!(store.hint_counts(2, "Copy Link").unwrap(), (6, None, 0), "counters are per profile");
        assert!(store.export_profile(1).unwrap().contains("\"feature_hints\""));
        store.reset_profile(1, "S").unwrap();
        assert_eq!(store.hint_counts(1, "Copy Link").unwrap().2, 0);
        store.count_hint(2, "Reader", 1).unwrap();
        store.delete_profile(2).unwrap();
        assert_eq!(store.conn.query_row("SELECT COUNT(*) FROM feature_hints", [], |r| r.get::<_, i64>(0)).unwrap(), 0);
    }

    #[test]
    fn the_bookmarks_signature_moves_with_every_add_edit_and_delete_even_within_one_millisecond() {
        let store = Store::open_in_memory().unwrap();
        let one = store.create_profile("One", "uuid-1", false).unwrap().id;
        assert_eq!(store.bookmarks_signature(one).unwrap().0, 0);
        let mark = store.add_bookmark(one, None, Some("https://a.test/"), "A", 1).unwrap().id;
        let folder = store.add_bookmark(one, None, None, "F", 1).unwrap().id;
        let mut seen = store.bookmarks_signature(one).unwrap();
        assert_eq!(seen.0, 2);
        let mut moved_on = |change: &dyn Fn(&Store)| {
            change(&store);
            let now = store.bookmarks_signature(one).unwrap();
            assert_ne!(now, seen);
            seen = now;
        };
        moved_on(&|s| s.rename_bookmark(mark, "AA").unwrap());
        moved_on(&|s| s.rename_bookmark(mark, "AAA").unwrap());
        moved_on(&|s| s.place_bookmark(folder, None, Some(mark)).unwrap());
        moved_on(&|s| s.move_bookmark(mark, Some(folder)).unwrap());
        moved_on(&|s| s.delete_bookmark(mark).unwrap());
    }

    #[test]
    fn a_placed_bookmark_lands_before_its_neighbour_and_never_inside_itself() {
        let store = Store::open_in_memory().unwrap();
        let p = store.create_profile("P", "uuid", false).unwrap().id;
        let add = |parent, url: Option<&str>| store.add_bookmark(p, parent, url, "", 1).unwrap().id;
        let (a, b, folder) = (add(None, Some("https://a.test/")), add(None, Some("https://b.test/")), add(None, None));
        let inner = add(Some(folder), None);
        let order = |parent: Option<Id>| store.bookmarks(p).unwrap().into_iter().filter(|m| m.parent_id == parent).map(|m| m.id).collect::<Vec<_>>();
        store.place_bookmark(folder, None, Some(a)).unwrap();
        assert_eq!(order(None), [folder, a, b]);
        store.place_bookmark(a, Some(folder), Some(inner)).unwrap();
        assert_eq!((order(None), order(Some(folder))), (vec![folder, b], vec![a, inner]));
        store.place_bookmark(b, None, None).unwrap();
        assert_eq!(order(None), [folder, b]);
        assert!(store.place_bookmark(folder, Some(inner), None).is_err());
        assert!(store.place_bookmark(b, Some(a), None).is_err());
        assert_eq!((order(None), order(Some(folder))), (vec![folder, b], vec![a, inner]));
    }

    #[test]
    fn chats_are_clean_capped_per_profile_and_go_with_the_profile_and_its_reset() {
        let mut store = store_before("CREATE TABLE chats");
        store.conn.execute_batch("INSERT INTO profiles (id, name, data_store_uuid, created_at) VALUES (1, 'P', 'u1', 5), (2, 'Q', 'u2', 6);").unwrap();
        store.migrate().unwrap();
        let private = store.create_profile("Private", "u3", true).unwrap().id;
        let turn = |you: bool, text: &str| ChatTurn { you, text: text.into(), by: (!you).then(|| "M".into()), interrupted: false, command: you };
        let turns = [turn(true, "Why\u{202e}?"), turn(false, "Because\u{7}.")];
        let sources = [("https://a.test/p".to_owned(), 0)];
        let id = store.save_chat(1, None, Some(" Why\n sky "), &turns, &sources).unwrap();
        let chat = store.chat(1, id).unwrap().unwrap();
        assert_eq!(chat.title, "Why sky");
        assert_eq!(chat.turns, [turn(true, "Why?"), turn(false, "Because.")]);
        assert_eq!(chat.sources, sources);
        assert_eq!(store.save_chat(1, Some(id), None, &turns[..1], &[]).unwrap(), id);
        assert_eq!(store.chat(1, id).unwrap().unwrap().title, "Why sky", "None keeps the title");
        assert!(store.save_chat(1, None, None, &turns, &[]).is_err(), "a new chat needs a title");
        assert_eq!(store.chat(1, id).unwrap().unwrap().turns.len(), 1);
        assert!(store.chat(2, id).unwrap().is_none(), "chats are per profile");
        assert!(store.save_chat(2, Some(id), Some("x"), &turns, &[]).is_err(), "another profile cannot edit it");
        assert!(store.save_chat(private, None, Some("x"), &turns, &[]).is_err(), "nothing of a private profile is written");
        assert!(store.save_chat(1, None, Some("x"), &[], &[]).is_err(), "an empty chat is not kept");
        assert!(store.save_chat(1, None, Some(" "), &turns, &[]).is_err());
        assert!(store.save_chat(1, None, Some("x"), &[turn(true, &"x".repeat(MAX_CHAT))], &[]).is_err());
        store.rename_chat(1, id, "Sky").unwrap();
        assert!(matches!(store.rename_chat(2, id, "Not mine"), Err(Error::Invalid(MISSING_CHAT))), "another profile's chat is not renamed");
        assert!(matches!(store.rename_chat(1, id, " "), Err(Error::Invalid(what)) if what != MISSING_CHAT), "a bad title is told apart from a missing chat");
        assert_eq!(store.chat_titles(1).unwrap().iter().map(|c| c.title.as_str()).collect::<Vec<_>>(), ["Sky"]);
        assert!(store.rename_chat(1, id, "\u{200b}").is_err());
        store.delete_chat(2, id).unwrap();
        assert_eq!(store.chat_titles(1).unwrap().len(), 1, "another profile's id deletes nothing");
        assert!(store.export_profile(1).unwrap().contains("\"chats\""));
        let seen = store.chat_changes();
        store.reset_profile(1, "S").unwrap();
        assert!(store.chat_titles(1).unwrap().is_empty());
        assert!(store.chat_changes() > seen, "a reset tells the sidebar its chats went");
        store.save_chat(2, None, Some("x"), &turns, &[]).unwrap();
        let seen = store.chat_changes();
        store.empty_profile(2).unwrap();
        assert!(store.chat_titles(2).unwrap().is_empty() && store.chat_changes() > seen);
        store.save_chat(2, None, Some("x"), &turns, &[]).unwrap();
        store.delete_chats(2).unwrap();
        assert!(store.chat_titles(2).unwrap().is_empty());
        store.save_chat(2, None, Some("x"), &turns, &[]).unwrap();
        store.delete_profile(2).unwrap();
        assert_eq!(store.conn.query_row("SELECT COUNT(*) FROM chats", [], |r| r.get::<_, i64>(0)).unwrap(), 0);
    }

    #[test]
    fn notes_are_clean_capped_per_profile_and_go_with_the_profile_and_its_reset() {
        let mut store = store_before("CREATE TABLE notes");
        store.conn.execute_batch("INSERT INTO profiles (id, name, data_store_uuid, created_at) VALUES (1, 'P', 'u1', 5), (2, 'Q', 'u2', 6);").unwrap();
        store.migrate().unwrap();
        let note = store.save_note(1, None, " Reef\n\u{202e}trip\u{7} ", "Day 1\u{200b}\n\tsnorkel\u{feff}").unwrap();
        assert_eq!((note.title.as_str(), note.body.as_str()), ("Reef trip", "Day 1\n\tsnorkel"));
        let edited = store.save_note(1, Some(note.id), "Reef trip", "Day 2").unwrap();
        assert_eq!(edited.id, note.id);
        store.save_note(1, None, "", "Only text").unwrap();
        assert_eq!(store.notes(1).unwrap().iter().map(|n| n.body.as_str()).collect::<Vec<_>>(), ["Only text", "Day 2"]);
        assert!(store.notes(2).unwrap().is_empty(), "notes are per profile");
        assert!(store.save_note(2, Some(note.id), "x", "y").is_err(), "another profile cannot edit it");
        for (title, body) in [("", " \n"), ("\u{202e}", "\u{200b}"), (&"t".repeat(MAX_NOTE_TITLE + 1), "x"), ("t", &"x".repeat(MAX_NOTE + 1))] {
            assert!(store.save_note(1, None, title, body).is_err(), "{title:?}");
        }
        assert!(store.save_note(1, Some(9999), "t", "x").is_err(), "no such note");
        assert!(store.save_note(1, None, &"é".repeat(MAX_NOTE_TITLE), "x").is_ok(), "the title limit counts characters");
        assert!(store.save_note(1, None, &"é".repeat(MAX_NOTE_TITLE + 1), "x").is_err());
        store.delete_note(1, store.notes(1).unwrap()[0].id).unwrap();
        store.delete_note(2, note.id).unwrap();
        assert_eq!(store.notes(1).unwrap().len(), 2, "another profile's id deletes nothing");
        assert!(store.export_profile(1).unwrap().contains("\"notes\""));
        store.reset_profile(1, "S").unwrap();
        assert!(store.notes(1).unwrap().is_empty());
        store.save_note(2, None, "x", "y").unwrap();
        store.delete_profile(2).unwrap();
        assert_eq!(store.conn.query_row("SELECT COUNT(*) FROM notes", [], |r| r.get::<_, i64>(0)).unwrap(), 0);
    }

    fn easel_note(text: &str, frame: (f32, f32, f32, f32)) -> EaselItem {
        EaselItem { id: 0, easel_id: 0, kind: EaselItemKind::Note, live: false, frame, text: text.into(), url: String::new(), image: None }
    }

    #[test]
    fn live_clips_stay_within_their_easel_cap_and_refresh_only_their_own_picture() {
        let store = Store::open_in_memory().unwrap();
        let (p, q) = (store.create_profile("P", "u1", false).unwrap().id, store.create_profile("Q", "u2", false).unwrap().id);
        let easel = store.save_easel(p, None, "t").unwrap().id;
        let png = b"\x89PNG\r\n\x1a\nrest".to_vec();
        let clip = EaselItem { kind: EaselItemKind::Clip, url: "https://a.test/p".into(), image: Some(png.clone()), ..easel_note("", (0., 0., 100., 100.)) };
        assert!(store.add_easel_item(p, easel, &EaselItem { live: true, ..clip.clone() }).is_err(), "a clip starts not live");
        let note = store.add_easel_item(p, easel, &easel_note("n", (0., 0., 100., 100.))).unwrap();
        assert!(store.set_easel_live(p, note, true).is_err(), "a note is never live");
        let clips: Vec<Id> = (0..=MAX_LIVE_CLIPS).map(|_| store.add_easel_item(p, easel, &clip).unwrap()).collect();
        assert!(store.refresh_easel_clip(p, clips[0], &png).is_err(), "only a live clip is refreshed");
        for id in &clips[..MAX_LIVE_CLIPS] {
            store.set_easel_live(p, *id, true).unwrap();
        }
        store.set_easel_live(p, clips[0], true).unwrap();
        assert!(store.set_easel_live(p, clips[MAX_LIVE_CLIPS], true).is_err(), "at most MAX_LIVE_CLIPS per easel");
        assert!(store.set_easel_live(q, clips[1], false).is_err(), "not another profile's clip");
        store.set_easel_live(p, clips[1], false).unwrap();
        store.set_easel_live(p, clips[MAX_LIVE_CLIPS], true).unwrap();
        let live: Vec<bool> = store.easel_items(p, easel).unwrap().iter().map(|i| i.live).collect();
        assert_eq!(live.iter().filter(|l| **l).count(), MAX_LIVE_CLIPS);
        let fresh = b"\x89PNG\r\n\x1a\nnew".to_vec();
        store.refresh_easel_clip(p, clips[0], &fresh).unwrap();
        assert_eq!(store.easel_image(p, clips[0]).unwrap(), Some(fresh));
        assert!(store.refresh_easel_clip(q, clips[0], &png).is_err(), "not another profile's clip");
        assert!(store.refresh_easel_clip(p, clips[0], b"GIF89a").is_err());
        assert!(store.refresh_easel_clip(p, clips[0], &[png.as_slice(), &vec![0; MAX_CLIP]].concat()).is_err());
    }

    #[test]
    fn easels_are_clean_checked_per_profile_and_go_with_the_profile_and_its_reset() {
        let mut store = store_before("CREATE TABLE easels");
        store.conn.execute_batch("INSERT INTO profiles (id, name, data_store_uuid, created_at) VALUES (1, 'P', 'u1', 5), (2, 'Q', 'u2', 6);").unwrap();
        store.migrate().unwrap();
        let easel = store.save_easel(1, None, " Reef\n\u{202e}ideas ").unwrap();
        assert_eq!(easel.title, "Reef ideas");
        assert!(store.save_easel(2, Some(easel.id), "x").is_err(), "another profile cannot rename it");
        for title in ["", " \u{200b}", &"t".repeat(MAX_EASEL_TITLE + 1)] {
            assert!(store.save_easel(1, None, title).is_err(), "{title:?}");
        }
        let at = (10., 20., 200., 120.);
        let note = store.add_easel_item(1, easel.id, &easel_note("Day 1\u{200b}", at)).unwrap();
        assert_eq!(store.easel_items(1, easel.id).unwrap()[0].text, "Day 1");
        let png = b"\x89PNG\r\n\x1a\nrest".to_vec();
        let clip = EaselItem { kind: EaselItemKind::Clip, url: "https://a.test/p".into(), image: Some(png.clone()), ..easel_note("", at) };
        let clip_id = store.add_easel_item(1, easel.id, &clip).unwrap();
        assert_eq!(store.easel_image(1, clip_id).unwrap(), Some(png.clone()));
        assert_eq!(store.easel_image(2, clip_id).unwrap(), None, "not another profile's picture");
        assert_eq!(store.easel_items(1, easel.id).unwrap()[1].image, None, "pictures load one by one");
        let refused = [
            easel_note(" ", at),
            easel_note("x", (-1., 0., 100., 100.)),
            easel_note("x", (0., 0., 10., 100.)),
            easel_note("x", (EASEL_CANVAS.0 - 50., 0., 100., 100.)),
            easel_note("x", (f32::NAN, 0., 100., 100.)),
            easel_note(&"x".repeat(MAX_EASEL_TEXT + 1), at),
            EaselItem { image: Some(b"GIF89a".to_vec()), ..clip.clone() },
            EaselItem { image: Some([png.as_slice(), &vec![0; MAX_CLIP]].concat()), ..clip.clone() },
            EaselItem { url: "javascript:alert(1)".into(), ..clip.clone() },
            EaselItem { url: "https://a.test/\n".into(), ..clip.clone() },
            EaselItem { image: None, ..clip.clone() },
        ];
        for item in &refused {
            assert!(store.add_easel_item(1, easel.id, item).is_err(), "{:?}", (&item.frame, &item.url));
        }
        assert!(store.add_easel_item(2, easel.id, &easel_note("x", at)).is_err(), "not into another profile's easel");
        assert!(store.easel_items(2, easel.id).unwrap().is_empty());
        store.move_easel_item(1, note, (30., 40., 220., 130.)).unwrap();
        assert!(store.move_easel_item(2, note, (0., 0., 100., 100.)).is_err());
        assert!(store.move_easel_item(1, note, (0., 1., 100., EASEL_CANVAS.1)).is_err());
        assert_eq!(store.easel_items(1, easel.id).unwrap()[0].frame, (30., 40., 220., 130.));
        store.delete_easel_item(2, note).unwrap();
        assert_eq!(store.easel_items(1, easel.id).unwrap().len(), 2, "another profile's id deletes nothing");
        assert!(store.export_profile(1).unwrap().contains("\"easel_items\""));
        store.reset_profile(1, "S").unwrap();
        assert!(store.easels(1).unwrap().is_empty());
        let other = store.save_easel(2, None, "Q").unwrap();
        store.add_easel_item(2, other.id, &easel_note("x", at)).unwrap();
        store.delete_profile(2).unwrap();
        assert_eq!(store.conn.query_row("SELECT COUNT(*) FROM easel_items", [], |r| r.get::<_, i64>(0)).unwrap(), 0);
    }

    #[test]
    fn easels_are_never_written_for_a_private_profile_and_stop_at_their_caps() {
        let store = Store::open_in_memory().unwrap();
        let private = store.create_profile("Private", "u-p", true).unwrap().id;
        assert!(store.save_easel(private, None, "t").is_err());
        let saved = store.create_profile("P", "u1", false).unwrap().id;
        let easel = store.save_easel(saved, None, "t").unwrap().id;
        let at = (0., 0., 100., 100.);
        for _ in 0..MAX_EASEL_ITEMS {
            store.add_easel_item(saved, easel, &easel_note("x", at)).unwrap();
        }
        assert!(store.add_easel_item(saved, easel, &easel_note("x", at)).is_err());
        for i in 1..MAX_EASELS {
            store.save_easel(saved, None, &i.to_string()).unwrap();
        }
        assert!(store.save_easel(saved, None, "one more").is_err());
        store.conn.execute("UPDATE profiles SET is_private = 1 WHERE id = ?1", [saved]).unwrap();
        store.delete_easel_item(saved, 1).unwrap();
        assert!(store.add_easel_item(saved, easel, &easel_note("x", at)).is_err(), "no item added once private");
        assert!(store.save_easel(saved, Some(easel), "renamed").is_err(), "nor renamed once private");
    }

    #[test]
    fn notes_are_never_written_for_a_private_profile_and_stop_at_the_cap() {
        let store = Store::open_in_memory().unwrap();
        let private = store.create_profile("Private", "u-p", true).unwrap().id;
        assert!(matches!(store.save_note(private, None, "t", "x"), Err(Error::Invalid("note"))));
        assert!(store.notes(private).unwrap().is_empty());
        let saved = store.create_profile("P", "u1", false).unwrap().id;
        let id = store.save_note(saved, None, "t", "x").unwrap().id;
        store.conn.execute("UPDATE profiles SET is_private = 1 WHERE id = ?1", [saved]).unwrap();
        assert!(store.save_note(saved, Some(id), "t", "changed").is_err(), "nor edited once private");
        store.conn.execute("UPDATE profiles SET is_private = 0 WHERE id = ?1", [saved]).unwrap();
        for i in 1..MAX_NOTES {
            store.save_note(saved, None, &i.to_string(), "x").unwrap();
        }
        assert!(store.save_note(saved, None, "one more", "x").is_err());
        assert!(store.save_note(saved, Some(id), "t", "an edit still saves").is_ok());
    }

    #[test]
    fn snippets_are_checked_per_profile_and_go_with_the_profile_and_its_reset() {
        let mut store = store_before("CREATE TABLE snippets");
        store.conn.execute_batch("INSERT INTO profiles (id, name, data_store_uuid, created_at) VALUES (1, 'P', 'u1', 5), (2, 'Q', 'u2', 6);").unwrap();
        store.migrate().unwrap();
        let sig = store.save_snippet(1, "sig", "Best,\nAda").unwrap();
        assert_eq!(store.save_snippet(1, "sig", "Thanks,\nAda").unwrap().id, sig.id, "a name keeps its row");
        store.save_snippet(1, "addr", "1 Reef Road").unwrap();
        assert_eq!(
            store.snippets(1).unwrap().iter().map(|s| (s.name.as_str(), s.body.as_str())).collect::<Vec<_>>(),
            [("addr", "1 Reef Road"), ("sig", "Thanks,\nAda")]
        );
        assert!(store.snippets(2).unwrap().is_empty(), "snippets are per profile");
        for (name, body) in [
            ("", "x"),
            ("Sig", "x"),
            ("a b", "x"),
            (";sig", "x"),
            (&"a".repeat(MAX_SNIPPET_NAME + 1), "x"),
            ("ok", " \n"),
            ("ok", &"x".repeat(MAX_SNIPPET + 1)),
        ] {
            assert!(store.save_snippet(1, name, body).is_err(), "{name:?}");
        }
        store.delete_snippet(2, sig.id).unwrap();
        assert_eq!(store.snippets(1).unwrap().len(), 2, "another profile's id deletes nothing");
        assert!(store.export_profile(1).unwrap().contains("\"snippets\""));
        store.reset_profile(1, "S").unwrap();
        assert!(store.snippets(1).unwrap().is_empty());
        store.save_snippet(2, "x", "y").unwrap();
        store.delete_profile(2).unwrap();
        assert_eq!(store.conn.query_row("SELECT COUNT(*) FROM snippets", [], |r| r.get::<_, i64>(0)).unwrap(), 0);
    }

    #[test]
    fn quick_links_are_kept_per_profile_in_order_and_go_with_the_profile_and_its_reset() {
        let mut store = store_before("CREATE TABLE quick_links");
        store.conn.execute_batch("INSERT INTO profiles (id, name, data_store_uuid, created_at) VALUES (1, 'P', 'u1', 5), (2, 'Q', 'u2', 6);").unwrap();
        store.migrate().unwrap();
        assert_eq!(store.quick_links(1).unwrap(), None, "nothing saved yet");
        let links = vec![("B\u{202e}ee".to_owned(), "https://b.test/".to_owned()), ("A".to_owned(), "https://a.test/".to_owned())];
        store.set_quick_links(1, &links).unwrap();
        assert_eq!(store.quick_links(1).unwrap().unwrap(), [("Bee".to_owned(), "https://b.test/".to_owned()), links[1].clone()]);
        store.set_quick_links(1, &[]).unwrap();
        assert_eq!(store.quick_links(1).unwrap(), Some(vec![]), "an emptied list stays saved");
        assert_eq!(store.quick_links(2).unwrap(), None, "quick links are per profile");
        assert!(store.set_quick_links(1, &vec![links[1].clone(); MAX_QUICK_LINKS + 1]).is_err());
        assert!(store.set_quick_links(3, &links).is_err(), "no such profile");
        let private = store.create_profile("Private", "u-p", true).unwrap().id;
        assert!(store.set_quick_links(private, &links).is_err());
        assert_eq!(store.quick_links(private).unwrap(), None);
        store.set_quick_links(1, &links).unwrap();
        assert!(store.export_profile(1).unwrap().contains("\"quick_links\""));
        store.reset_profile(1, "S").unwrap();
        assert_eq!(store.quick_links(1).unwrap(), None);
        store.set_quick_links(2, &links).unwrap();
        store.delete_profile(2).unwrap();
        assert_eq!(store.conn.query_row("SELECT COUNT(*) FROM quick_links", [], |r| r.get::<_, i64>(0)).unwrap(), 0);
    }

    #[test]
    fn snippets_and_hints_skip_private_profiles_and_texts_drop_invisible_characters() {
        let store = Store::open_in_memory().unwrap();
        let private = store.create_profile("Private", "u-p", true).unwrap().id;
        assert!(matches!(store.save_snippet(private, "sig", "x"), Err(Error::Invalid("snippet"))));
        assert!(store.snippets(private).unwrap().is_empty());
        assert!(store.count_hint(private, "Reader", 1).is_err());
        assert_eq!(store.hint_counts(private, "Reader").unwrap().2, 0);
        let saved = store.create_profile("P", "u1", false).unwrap().id;
        assert_eq!(store.save_snippet(saved, "sig", "Best\u{202e},\u{7}\n\tAda\u{200b}").unwrap().body, "Best,\n\tAda");
        assert_eq!(store.snippets(saved).unwrap()[0].body, "Best,\n\tAda");
        assert!(store.save_snippet(saved, "blank", "\u{200b}\u{7}").is_err());
        let command = store.create_ai_command(saved, "Short", "Shorten\u{202e} {page}\u{7}\n").unwrap();
        assert_eq!(command.template, "Shorten {page}\n");
        store.update_ai_command(saved, command.id, "Short", "a\u{2066}b").unwrap();
        assert_eq!(store.ai_commands(saved).unwrap()[0].template, "ab");
    }

    #[test]
    fn ai_commands_upgrade_stay_per_profile_and_go_with_the_profile_and_its_reset() {
        let mut store = store_before("CREATE TABLE ai_commands");
        store.conn.execute_batch("INSERT INTO profiles (id, name, data_store_uuid) VALUES (1, 'P', 'u1'), (2, 'Q', 'u2');").unwrap();
        store.migrate().unwrap();
        assert!(!store.profile(1).unwrap().ai_enabled);
        store.set_profile_ai(1, true).unwrap();
        assert!(store.profile(1).unwrap().ai_enabled && !store.profile(2).unwrap().ai_enabled);
        let tldr = store.create_ai_command(1, "TL;DR", "Shorten {page}").unwrap();
        let other = store.create_ai_command(2, "Other", "x").unwrap();
        assert!(store.create_ai_command(1, " ", "x").is_err());
        assert!(store.create_ai_command(1, "Big", &"x".repeat(MAX_AI_TEMPLATE + 1)).is_err());
        for name in [
            "a".repeat(MAX_AI_NAME + 1),
            "Line\nbreak".into(),
            "Bell\u{7}".into(),
            "rtl\u{202e}".into(),
            "iso\u{2066}".into(),
            "Summ\u{AD}arize".into(),
            "x\u{FE0F}".into(),
        ] {
            assert!(store.create_ai_command(1, &name, "x").is_err(), "{name:?}");
            assert!(store.update_ai_command(1, tldr.id, &name, "x").is_err(), "{name:?}");
        }
        assert!(store.create_ai_command(2, &"é".repeat(MAX_AI_NAME / 2), "x").is_ok_and(|c| store.delete_ai_command(2, c.id).is_ok()));
        store.update_ai_command(2, tldr.id, "Taken", "y").unwrap();
        store.delete_ai_command(2, tldr.id).unwrap();
        assert_eq!(store.ai_commands(1).unwrap(), std::slice::from_ref(&tldr), "another profile cannot change it");
        store.update_ai_command(1, tldr.id, "Short", "Shorten {selection}").unwrap();
        assert_eq!(store.ai_commands(1).unwrap()[0].template, "Shorten {selection}");
        assert!(store.export_profile(1).unwrap().contains("\"ai_commands\""));
        store.reset_profile(1, "S").unwrap();
        assert!(store.ai_commands(1).unwrap().is_empty());
        assert_eq!(store.ai_commands(2).unwrap(), [other]);
        store.delete_profile(2).unwrap();
        assert_eq!(store.conn.query_row("SELECT COUNT(*) FROM ai_commands", [], |r| r.get::<_, i64>(0)).unwrap(), 0);
    }

    #[test]
    fn trailing_dot_overrides_are_merged_into_the_plain_host() {
        let store = Store::open_in_memory().unwrap();
        let p = store.create_profile("P", "uuid", false).unwrap().id;
        store.set_site_override(p, "a.test.", Some(ShieldLevel::Lockdown)).unwrap();
        store.set_site_override(p, "b.test.", Some(ShieldLevel::Strict)).unwrap();
        store.set_site_override(p, "b.test", Some(ShieldLevel::Standard)).unwrap();
        let merge = MIGRATIONS.iter().find(|m| m.contains("rtrim(host, '.')")).unwrap();
        store.conn.execute_batch(merge).unwrap();
        let mut rows = store.site_overrides(p).unwrap();
        rows.sort();
        assert_eq!(rows, [("a.test".to_owned(), ShieldLevel::Lockdown), ("b.test".to_owned(), ShieldLevel::Standard)]);
    }

    #[test]
    fn zapped_elements_round_trip_and_go_with_history() {
        let mut store = store_before("CREATE TABLE zapped_elements");
        store.conn.execute_batch("INSERT INTO profiles (id, name, data_store_uuid) VALUES (1, 'P', 'u1');").unwrap();
        store.migrate().unwrap();
        for (host, selector) in [("b.test", ".x"), ("a.test", "#top"), ("a.test", ".ad"), ("a.test", "#top")] {
            store.zap_element(1, host, selector).unwrap();
        }
        let row = |h: &str, s: &str| (h.to_owned(), s.to_owned());
        assert_eq!(store.zapped_elements(1).unwrap(), [row("a.test", "#top"), row("a.test", ".ad"), row("b.test", ".x")]);
        store.unzap_element(1, "a.test", Some("#top")).unwrap();
        assert_eq!(store.zapped_elements(1).unwrap(), [row("a.test", ".ad"), row("b.test", ".x")]);
        store.unzap_element(1, "a.test", None).unwrap();
        assert_eq!(store.zapped_elements(1).unwrap(), [row("b.test", ".x")]);
        store.clear_history(1).unwrap();
        assert!(store.zapped_elements(1).unwrap().is_empty());
    }

    #[test]
    fn site_scripts_start_off_are_capped_and_imports_switch_them_off() {
        let store = Store::open_in_memory().unwrap();
        let p = store.create_profile("P", "uuid", false).unwrap().id;
        store.set_site_script(p, "a.test", "console.log(1)").unwrap();
        assert!(!store.site_script_for(p, "a.test").unwrap().unwrap().enabled);
        store.set_site_script_enabled(p, "a.test", true).unwrap();
        store.set_site_script(p, "a.test", "console.log(2)").unwrap();
        assert_eq!(store.site_scripts(p).unwrap(), vec![SiteScript { host: "a.test".into(), js: "console.log(2)".into(), enabled: true }]);
        store.import_site_script(p, "a.test", "alert(3)").unwrap();
        assert_eq!(store.site_script_for(p, "a.test").unwrap().unwrap(), SiteScript { host: "a.test".into(), js: "alert(3)".into(), enabled: false });
        assert!(store.set_site_script(p, "b.test", &"x".repeat(MAX_SITE_SCRIPT + 1)).is_err());
        assert!(store.import_site_script(p, "b.test", &"x".repeat(MAX_SITE_SCRIPT + 1)).is_err());
        for host in ["", "a.test.", "A.test", "[::1]", "a b"] {
            assert!(store.set_site_script(p, host, "1").is_err() && store.import_site_script(p, host, "1").is_err(), "{host}");
        }
        store.set_site_script(p, "my_app.test", "1").unwrap();
        store.set_site_script(p, "my_app.test", "").unwrap();
        store.set_site_script(p, "a.test", " \n").unwrap();
        assert!(store.site_scripts(p).unwrap().is_empty());
    }

    #[test]
    fn ai_features_start_off_per_profile_and_go_with_a_reset() {
        let store = Store::open_in_memory().unwrap();
        let (a, b) = (store.create_profile("A", "a", false).unwrap().id, store.create_profile("B", "b", false).unwrap().id);
        assert!(!store.ai_feature(a, "history"));
        store.set_ai_feature(a, "history", true).unwrap();
        store.set_ai_feature(a, "history", true).unwrap();
        assert!(store.ai_feature(a, "history") && !store.ai_feature(b, "history") && !store.ai_feature(a, "tidy_titles"));
        store.reset_profile(a, "Space").unwrap();
        assert!(!store.ai_feature(a, "history"), "Delete everything switches them off again");
        store.set_ai_feature(b, "history", true).unwrap();
        store.set_ai_feature(b, "history", false).unwrap();
        assert!(!store.ai_feature(b, "history"));
    }

    #[test]
    fn site_css_is_capped_and_blank_removes_it() {
        let store = Store::open_in_memory().unwrap();
        let p = store.create_profile("P", "uuid", false).unwrap().id;
        store.set_site_css(p, "a.test", "body { color: red }").unwrap();
        store.set_site_css(p, "a.test", "p { margin: 0 }").unwrap();
        assert!(store.set_site_css(p, "b.test", &"x".repeat(MAX_SITE_CSS + 1)).is_err());
        store.set_site_css(p, "b.test", &"x".repeat(MAX_SITE_CSS)).unwrap();
        assert_eq!(store.site_css(p).unwrap()[0], ("a.test".to_owned(), "p { margin: 0 }".to_owned()));
        store.set_site_css(p, "b.test", " \n").unwrap();
        assert_eq!(store.site_css(p).unwrap().len(), 1);
    }

    #[test]
    fn an_unlisted_new_group_is_placed_once_after_the_listed_ones() {
        let store = Store::open_in_memory().unwrap();
        let p = store.create_profile("P", "uuid", false).unwrap();
        let space = store.create_space(p.id, "S", "").unwrap().id;
        let (a, b) = (store.create_group(space, "A").unwrap().id, store.create_group(space, "B").unwrap().id);
        let layout = Layout { new_groups: vec![("N".into(), String::new(), String::new())], groups: vec![Slot::Group(b)], ..Default::default() };
        let created = store.apply_layout(space, &layout).unwrap();
        let groups = store.groups(space).unwrap();
        assert_eq!(groups.iter().map(|g| (g.id, g.position)).collect::<Vec<_>>(), [(b, 0), (a, 1), (created[0], 2)]);
    }

    #[test]
    fn a_layout_applies_whole_and_refuses_other_spaces() {
        let store = Store::open_in_memory().unwrap();
        let p = store.create_profile("P", "uuid", false).unwrap();
        let (space, other) = (store.create_space(p.id, "S", "").unwrap().id, store.create_space(p.id, "O", "").unwrap().id);
        let add = |space: Id, url: &str| store.create_tab(space, TabKind::Ephemeral, None, url, "").unwrap().id;
        let (a, b, c) = (add(space, "https://a.test/"), add(space, "https://b.test/"), add(space, "https://c.test/"));
        let pinned = store.create_tab(space, TabKind::Pinned, None, "https://p.test/", "").unwrap().id;
        let old = store.create_group(space, "Old").unwrap();
        store.update_group(old.id, "Old", true).unwrap();
        let foreign = store.create_group(other, "Foreign").unwrap();
        let layout = Layout {
            new_groups: vec![("New".into(), "blue".into(), "star".into())],
            tabs: vec![(c, Slot::New(0)), (a, Slot::Group(old.id)), (pinned, Slot::Loose), (9999, Slot::Loose)],
            groups: vec![Slot::New(0), Slot::Group(old.id)],
            ..Default::default()
        };
        let created = store.apply_layout(space, &layout).unwrap();
        let tabs = store.tabs(space).unwrap();
        let tab = |id: Id| tabs.iter().find(|t| t.id == id).unwrap().clone();
        assert_eq!((tab(c).group_id, tab(a).group_id, tab(b).group_id), (Some(created[0]), Some(old.id), None));
        assert_eq!((tab(c).position, tab(a).position, tab(b).position), (0, 1, 2), "an unlisted tab keeps its order after the listed ones");
        assert_eq!(tab(pinned).kind, TabKind::Pinned, "a pinned tab is not part of a layout");
        let groups = store.groups(space).unwrap();
        assert_eq!(groups.iter().map(|g| (g.id, g.collapsed)).collect::<Vec<_>>(), [(created[0], false), (old.id, false)], "a group that gets a tab opens");
        assert_eq!((groups[0].color.as_str(), groups[0].icon.as_str()), ("blue", "star"));

        let before = store.tabs(space).unwrap();
        let into_foreign = Layout { tabs: vec![(b, Slot::Group(foreign.id))], ..Default::default() };
        assert!(store.apply_layout(space, &into_foreign).is_err());
        let foreign_tab = add(other, "https://d.test/");
        let with_foreign = Layout {
            new_groups: vec![("X".into(), String::new(), String::new())],
            tabs: vec![(b, Slot::New(0)), (foreign_tab, Slot::Loose)],
            ..Default::default()
        };
        assert!(store.apply_layout(space, &with_foreign).is_err());
        assert_eq!(store.tabs(space).unwrap(), before, "a refused layout changes nothing");
        assert_eq!(store.groups(space).unwrap().len(), 2);

        let drop = Layout {
            tabs: vec![(c, Slot::Loose)],
            drop_if_empty: vec![created[0], old.id, foreign.id],
            collapse: vec![old.id, foreign.id],
            ..Default::default()
        };
        store.apply_layout(space, &drop).unwrap();
        assert_eq!(
            store.groups(space).unwrap().iter().map(|g| (g.id, g.collapsed)).collect::<Vec<_>>(),
            [(old.id, true)],
            "only an empty group of the space is dropped"
        );
        assert!(!store.groups(other).unwrap()[0].collapsed);
        assert_eq!(store.groups(other).unwrap().len(), 1);
        assert_eq!(store.tabs(space).unwrap().len(), 4, "no tab is lost");
    }

    #[test]
    fn shield_sites_off_keeps_totals_without_hosts() {
        let store = Store::open_in_memory().unwrap();
        let p = store.create_profile("P", "u1", false).unwrap().id;
        store.count(p, Counter::HttpsUpgrades, 1, Some("a.test")).unwrap();
        store.set_setting(SHIELD_SITES, "off").unwrap();
        store.count(p, Counter::HttpsUpgrades, 2, Some("b.test")).unwrap();
        assert_eq!(store.shield_sites(p, 5).unwrap(), [("a.test".to_owned(), 1)], "no new host is kept");
        assert_eq!(store.shield_stats(p).unwrap().https_upgrades, 3, "the totals still count");
        store.clear_shield_sites().unwrap();
        assert!(store.shield_sites(p, 5).unwrap().is_empty());
    }

    #[test]
    fn a_layout_never_moves_a_tab_from_one_group_into_another() {
        let store = Store::open_in_memory().unwrap();
        let p = store.create_profile("P", "uuid", false).unwrap();
        let space = store.create_space(p.id, "S", "").unwrap().id;
        let tab = store.create_tab(space, TabKind::Ephemeral, None, "https://a.test/", "").unwrap().id;
        let (first, second) = (store.create_group(space, "A").unwrap().id, store.create_group(space, "B").unwrap().id);
        store.set_tab_group(tab, Some(first)).unwrap();
        let other = store.create_tab(space, TabKind::Ephemeral, None, "https://b.test/", "").unwrap().id;
        store.set_tab_group(other, Some(second)).unwrap();
        store.apply_layout(space, &Layout { tabs: vec![(tab, Slot::Group(second)), (other, Slot::Group(second))], ..Default::default() }).unwrap();
        let tabs = store.tabs(space).unwrap();
        let of = |id: Id| tabs.iter().find(|t| t.id == id).map(|t| (t.group_id, t.position)).unwrap();
        assert_eq!((of(other), of(tab)), ((Some(second), 0), (Some(first), 1)), "a refused tab keeps its group and goes after the placed ones");
        store.apply_layout(space, &Layout { tabs: vec![(tab, Slot::Loose)], ..Default::default() }).unwrap();
        assert_eq!(store.tabs(space).unwrap().iter().find(|t| t.id == tab).unwrap().group_id, None);
    }
}

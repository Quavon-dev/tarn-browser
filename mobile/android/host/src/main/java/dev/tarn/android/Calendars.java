// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

package dev.tarn.android;

import android.Manifest;
import android.app.Activity;
import android.content.ContentUris;
import android.content.pm.PackageManager;
import android.database.Cursor;
import android.net.Uri;
import android.provider.CalendarContract.Instances;

import org.json.JSONArray;

import java.util.TimeZone;

/** Today's events from the calendar provider, read only, for the sidebar calendar (threat model S36). */
final class Calendars {
    /** Request code of the permission prompt; clear of the owner check's and the folder picker's. */
    static final int ASK = 0x3000;
    private static final int UNASKED = 0;
    private static final int GRANTED = 1;
    private static final int DENIED = 2;
    private static final int ASKING = 0;
    private static final int MAX_EVENTS = 500;
    private static final String[] COLUMNS = {Instances.TITLE, Instances.BEGIN, Instances.END, Instances.ALL_DAY, Instances.EVENT_LOCATION, Instances.DESCRIPTION};
    private static final String SHOWN = Instances.VISIBLE + " = 1 AND (" + Instances.STATUS + " IS NULL OR " + Instances.STATUS + " != " + Instances.STATUS_CANCELED + ")";
    private static boolean refused;
    private static int answer = DENIED;

    private Calendars() {}

    private static boolean granted() {
        return Host.app != null && Host.app.checkSelfPermission(Manifest.permission.READ_CALENDAR) == PackageManager.PERMISSION_GRANTED;
    }

    /** 1 when Tarn may read, 2 once the user refused while Tarn runs, else 0. */
    static synchronized int access() {
        if (granted()) return GRANTED;
        return refused ? DENIED : UNASKED;
    }

    /** Shows the system's prompt; 1 when it opens, 0 without a window or while one is open. */
    static synchronized int ask() {
        Activity shown = Host.activity;
        if (shown == null || answer == ASKING) return 0;
        answer = ASKING;
        Host.MAIN.post(() -> shown.requestPermissions(new String[] {Manifest.permission.READ_CALENDAR}, ASK));
        return 1;
    }

    /** The prompt closed with the user's answer, or null when it was dismissed or its window went away. */
    static synchronized void answered(Boolean allowed) {
        if (answer != ASKING) return;
        answer = Boolean.TRUE.equals(allowed) ? GRANTED : DENIED;
        if (allowed != null) refused = !allowed;
    }

    /** 0 while the prompt is open, then 1 when the user allowed it, else 2. */
    static synchronized int answer() {
        return answer;
    }

    /** Seconds the local clock is east of UTC at {@code seconds} since the epoch. */
    static int utcOffset(String seconds) {
        return TimeZone.getDefault().getOffset(Long.parseLong(seconds) * 1000) / 1000;
    }

    /** The shown, not cancelled events overlapping [from, to) seconds as a JSON array of [title, start, end, all day, location, notes]; all-day times on the local clock. */
    static String events(String from, String to) {
        if (!granted()) return "[]";
        Uri.Builder uri = Instances.CONTENT_URI.buildUpon();
        ContentUris.appendId(uri, Long.parseLong(from) * 1000);
        ContentUris.appendId(uri, Long.parseLong(to) * 1000);
        JSONArray found = new JSONArray();
        TimeZone zone = TimeZone.getDefault();
        try (Cursor rows = Host.app.getContentResolver().query(uri.build(), COLUMNS, SHOWN, null, Instances.BEGIN)) {
            while (rows != null && rows.moveToNext() && found.length() < MAX_EVENTS) {
                boolean allDay = rows.getInt(3) != 0;
                long begin = rows.getLong(1);
                long end = rows.getLong(2);
                if (allDay) {
                    begin -= zone.getOffset(begin);
                    end -= zone.getOffset(end);
                }
                found.put(new JSONArray().put(text(rows, 0)).put(begin / 1000).put(end / 1000).put(allDay).put(text(rows, 4)).put(text(rows, 5)));
            }
        } catch (RuntimeException e) {
            return "[]";
        }
        return found.toString();
    }

    private static String text(Cursor rows, int column) {
        String value = rows.getString(column);
        return value == null ? "" : value;
    }
}

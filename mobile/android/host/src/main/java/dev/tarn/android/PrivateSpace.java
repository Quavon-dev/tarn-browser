// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

package dev.tarn.android;

import android.app.ActivityManager;
import android.content.Context;
import android.content.Intent;
import android.util.Log;

import java.io.File;
import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.security.SecureRandom;
import java.util.List;
import java.util.regex.Pattern;

public final class PrivateSpace {
    static final String EXTRA_SESSION = "dev.tarn.android.session";
    private static final String LOOKS_FILE = "looks.json";
    private static final String TAG = "tarn";
    private static final Pattern SESSION = Pattern.compile("^[0-9a-f]{32}$");
    private static final String PROCESS_SUFFIX = ":private";
    private static final String ORIGIN_VISITS = "shared_prefs/AwOriginVisitLoggerPrefs.xml";

    private static final String PICKED = "picked";
    private static final String PICKED_PRIVATELY = PICKED + "-private-";

    private PrivateSpace() {}

    static boolean valid(String session) {
        return session != null && SESSION.matcher(session).matches();
    }

    static String newSession() {
        byte[] bytes = new byte[16];
        new SecureRandom().nextBytes(bytes);
        StringBuilder hex = new StringBuilder();
        for (byte b : bytes) hex.append(String.format("%02x", b));
        return hex.toString();
    }

    static File root(Context context) {
        return new File(context.getDataDir(), "private");
    }

    static File sessionDir(Context context, String session) {
        return new File(root(context), session);
    }

    static File files(Context context, String session) {
        return new File(sessionDir(context, session), "files");
    }

    private static File tokens(Context context) {
        return new File(context.getNoBackupFilesDir(), "private-tokens");
    }

    static void open(Context context, String looks) {
        if (!running(context)) sweep(context, false);
        String session = newSession();
        if (!issueToken(context, session)) return;
        writeLooks(files(context, session), looks);
        context.startActivity(new Intent(context, PrivateActivity.class)
                .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
                .putExtra(EXTRA_SESSION, session));
    }

    private static void writeLooks(File files, String looks) {
        try {
            if (!files.isDirectory() && !files.mkdirs()) return;
            Files.write(new File(files, LOOKS_FILE).toPath(), looks.getBytes(StandardCharsets.UTF_8));
        } catch (IOException e) {
            Log.w(TAG, "private space opens with its own looks", e);
        }
    }

    private static boolean issueToken(Context context, String session) {
        File dir = tokens(context);
        try {
            return (dir.isDirectory() || dir.mkdirs()) && new File(dir, session).createNewFile();
        } catch (IOException e) {
            Log.e(TAG, "private session token not written", e);
            return false;
        }
    }

    static boolean consumeToken(Context context, String session) {
        return valid(session) && new File(tokens(context), session).delete();
    }

    static boolean running(Context context) {
        ActivityManager am = context.getSystemService(ActivityManager.class);
        List<ActivityManager.RunningAppProcessInfo> processes = am.getRunningAppProcesses();
        if (processes == null) return false;
        String name = context.getPackageName() + PROCESS_SUFFIX;
        for (ActivityManager.RunningAppProcessInfo info : processes) {
            if (name.equals(info.processName)) return true;
        }
        return false;
    }

    static int sweep(Context context, boolean originVisits) {
        int count = deleteTree(root(context)) + deleteTree(tokens(context)) + sweepCopies(context, PICKED_PRIVATELY);
        if (originVisits && new File(context.getDataDir(), ORIGIN_VISITS).delete()) count++;
        Hooks.log("private sweep removed " + count + " files");
        return count;
    }

    /** Copies of files the user picked or opened that the core never got to read and delete. */
    static void sweepCopies(Context context) {
        sweepCopies(context, PICKED);
        deleteTree(new File(context.getCacheDir(), BrowserActivity.OPENED));
    }

    private static int sweepCopies(Context context, String prefix) {
        File[] left = context.getCacheDir().listFiles((dir, name) -> name.startsWith(prefix));
        int count = 0;
        if (left != null) for (File copy : left) count += deleteTree(copy);
        return count;
    }

    /** An empty file for a copy of one the user picks; one of a private session goes with it if the core never deletes it. */
    public static File pickedCopy(Context context) throws IOException {
        String session = Host.privateSession;
        return File.createTempFile(session == null ? PICKED : PICKED_PRIVATELY + session, null, context.getCacheDir());
    }

    static int sweepSession(Context context, String session) {
        if (!valid(session)) return 0;
        int count = deleteTree(sessionDir(context, session)) + deleteTree(new File(tokens(context), session)) + sweepCopies(context, PICKED_PRIVATELY + session);
        Hooks.log("private session swept, " + count + " files");
        return count;
    }

    private static int deleteTree(File file) {
        int count = 0;
        File[] children = file.isDirectory() && !java.nio.file.Files.isSymbolicLink(file.toPath())
                ? file.listFiles() : null;
        if (children != null) {
            for (File child : children) count += deleteTree(child);
        }
        if (file.exists() && file.delete()) count++;
        return count;
    }
}

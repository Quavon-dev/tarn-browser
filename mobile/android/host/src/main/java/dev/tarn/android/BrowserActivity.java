// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

package dev.tarn.android;

import android.content.Intent;
import android.net.Uri;
import android.os.Bundle;

import java.io.File;
import java.io.IOException;
import java.io.InputStream;
import java.nio.file.Files;

public final class BrowserActivity extends ShellActivity {
    /** One byte past the largest space file the shell reads (`browser_core::space_share`), so a larger one is refused there. */
    private static final int MAX_SPACE_FILE = (1 << 20) + 1;
    private static final String OPENED = "opened";
    /** The app icon's shortcuts (`res/xml/shortcuts.xml`): `mode` names the window, as `browser_core::incoming::window_mode` reads it. */
    private static final String WINDOW = "de.quavon.tarn.WINDOW";

    @Override
    protected void onCreate(Bundle state) {
        super.onCreate(state);
        startShell(null, false);
        // A recreated activity's intent was handed in already.
        if (state == null) opened(getIntent());
    }

    @Override
    protected void onNewIntent(Intent intent) {
        super.onNewIntent(intent);
        opened(intent);
    }

    /** A web link goes to the shell as a link from another app; a shared space file is copied for the shell to read once. */
    private void opened(Intent intent) {
        if (intent != null && WINDOW.equals(intent.getAction())) {
            String mode = intent.getStringExtra("mode");
            if (mode != null) Host.linkOpened(mode);
            return;
        }
        Uri data = intent == null || !Intent.ACTION_VIEW.equals(intent.getAction()) ? null : intent.getData();
        String scheme = data == null ? null : data.getScheme();
        if ("http".equals(scheme) || "https".equals(scheme)) {
            Host.linkOpened(data.toString());
        } else if ("content".equals(scheme)) {
            File dir = new File(getCacheDir(), OPENED);
            new Thread(() -> copy(data, dir), "tarn-opened").start();
        }
    }

    private void copy(Uri data, File dir) {
        try (InputStream in = getContentResolver().openInputStream(data)) {
            if (in == null) return;
            java.io.ByteArrayOutputStream bytes = new java.io.ByteArrayOutputStream();
            byte[] buffer = new byte[64 * 1024];
            for (int n; bytes.size() < MAX_SPACE_FILE && (n = in.read(buffer, 0, Math.min(buffer.length, MAX_SPACE_FILE - bytes.size()))) > 0; ) {
                bytes.write(buffer, 0, n);
            }
            if (!dir.isDirectory() && !dir.mkdirs()) return;
            File file = File.createTempFile("space", ".tarnspace", dir);
            Files.write(file.toPath(), bytes.toByteArray());
            Host.MAIN.post(() -> {
                if (nsh != null) nsh.openUrl(Uri.fromFile(file).toString());
            });
        } catch (IOException | SecurityException e) {
            android.util.Log.w("tarn", "space file not read");
        }
    }
}

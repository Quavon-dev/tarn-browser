// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

package dev.tarn.android;

import android.content.ActivityNotFoundException;
import android.content.ClipData;
import android.content.Intent;
import android.content.pm.PackageManager;
import android.content.res.Configuration;
import android.net.Uri;
import android.os.Build;
import android.os.Bundle;
import android.view.KeyEvent;
import android.view.WindowManager;
import android.webkit.ValueCallback;
import android.webkit.WebChromeClient;

import androidx.activity.ComponentActivity;
import androidx.activity.EdgeToEdge;

abstract class ShellActivity extends ComponentActivity {
    private static final int CHOOSE_FILES = 1;
    Browser browser;
    private ValueCallback<Uri[]> chosen;

    void startShell(boolean noPersonalizedLearning) {
        EdgeToEdge.enable(this);
        browser = new Browser(this, noPersonalizedLearning);
    }

    /** Whether the list of recent apps may show what is on screen. */
    void picture(boolean on) {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            setRecentsScreenshotEnabled(on);
        } else {
            getWindow().setFlags(on ? 0 : WindowManager.LayoutParams.FLAG_SECURE, WindowManager.LayoutParams.FLAG_SECURE);
        }
    }

    void destroyShell() {
        if (browser == null) return;
        browser.close();
        browser = null;
    }

    @Override
    public boolean dispatchKeyEvent(KeyEvent event) {
        return browser != null && browser.key(event) || super.dispatchKeyEvent(event);
    }

    /** Android keeps saved state outside Tarn's folder and the private session's: titles, addresses and typed text never go there. */
    @Override
    protected void onSaveInstanceState(Bundle state) {
        super.onSaveInstanceState(state);
        state.clear();
    }

    @Override
    public void onConfigurationChanged(Configuration configuration) {
        super.onConfigurationChanged(configuration);
        if (browser == null) return;
        browser.tellAppearance(configuration);
        browser.tellWindow(configuration);
    }

    @Override
    protected void onResume() {
        super.onResume();
        Host.activity = this;
        Host.showWallpaper(this);
        if (browser != null) browser.front(true);
    }

    @Override
    protected void onPause() {
        if (browser != null) browser.front(false);
        super.onPause();
    }

    @Override
    protected void onStop() {
        if (browser != null) browser.away();
        super.onStop();
    }

    @Override
    protected void onUserLeaveHint() {
        super.onUserLeaveHint();
        Host.applyAppIcon();
    }

    boolean chooseFiles(ValueCallback<Uri[]> callback, WebChromeClient.FileChooserParams params) {
        if (chosen != null) chosen.onReceiveValue(null);
        chosen = callback;
        Intent intent = params.createIntent();
        if (params.getMode() == WebChromeClient.FileChooserParams.MODE_OPEN_MULTIPLE) {
            intent.putExtra(Intent.EXTRA_ALLOW_MULTIPLE, true);
        }
        try {
            startActivityForResult(intent, CHOOSE_FILES);
            return true;
        } catch (ActivityNotFoundException e) {
            chosen = null;
            return false;
        }
    }

    @Override
    @SuppressWarnings("deprecation")
    protected void onActivityResult(int requestCode, int resultCode, Intent data) {
        if ((requestCode & ~0x0fff) == Host.CONFIRM_OWNER) {
            Host.ownerScreenAnswered(requestCode, resultCode == RESULT_OK);
            return;
        }
        if (requestCode == Folders.PICK) {
            Folders.answered(resultCode == RESULT_OK ? data : null);
            return;
        }
        if (requestCode != CHOOSE_FILES || chosen == null) {
            super.onActivityResult(requestCode, resultCode, data);
            return;
        }
        ValueCallback<Uri[]> callback = chosen;
        chosen = null;
        ClipData clip = resultCode == RESULT_OK && data != null ? data.getClipData() : null;
        if (clip == null) {
            callback.onReceiveValue(WebChromeClient.FileChooserParams.parseResult(resultCode, data));
            return;
        }
        Uri[] uris = new Uri[clip.getItemCount()];
        for (int i = 0; i < uris.length; i++) uris[i] = clip.getItemAt(i).getUri();
        callback.onReceiveValue(uris);
    }

    @Override
    public void onRequestPermissionsResult(int requestCode, String[] permissions, int[] results) {
        if (requestCode == Calendars.ASK) {
            Calendars.answered(results.length == 0 ? null : results[0] == PackageManager.PERMISSION_GRANTED);
            return;
        }
        super.onRequestPermissionsResult(requestCode, permissions, results);
    }

    @Override
    protected void onDestroy() {
        if (chosen != null) chosen.onReceiveValue(null);
        chosen = null;
        if (Host.activity == this) {
            Host.activity = null;
            Host.ownerPromptGone();
            Folders.answered(null);
            Calendars.answered(null);
        }
        destroyShell();
        super.onDestroy();
    }
}

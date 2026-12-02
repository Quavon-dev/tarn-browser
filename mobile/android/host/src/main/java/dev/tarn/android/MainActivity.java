// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

package dev.tarn.android;

import android.os.Bundle;

public final class MainActivity extends ShellActivity {
    @Override
    protected void onCreate(Bundle state) {
        super.onCreate(state);
        startShell(null, false);
    }
}

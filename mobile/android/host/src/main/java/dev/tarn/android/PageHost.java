// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

package dev.tarn.android;

import android.content.Context;
import android.view.View;

import java.util.Map;

/** A web view of the page contract ({@code docs/mobile-plan.md}). */
interface PageHost {
    View view();

    void setProp(String name, Object value);

    void command(String name, Object args);

    void destroy();

    /** The way back to the browser that holds a {@link PageHost}. */
    interface Holder {
        Context getContext();

        void emit(String event, Map<String, Object> data);
    }
}

// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

package dev.tarn.android;

/**
 * The browser in {@code libtarn.so} ({@code mobile_core::session}), called on the main thread only. An activity may still
 * be closing while the next one has opened: only the last {@code owner} to open it reaches it.
 */
final class Shell {
    /** The one the browser is open for. */
    static long last;

    static {
        System.loadLibrary("tarn");
    }

    private Shell() {}

    static long owner() {
        return ++last;
    }

    /** Opens the browser in the folder {@link Native#start} named, in place of one open before; answers with the whole state. */
    static native String open(long owner);

    static native void close(long owner);

    static native String call(long owner, String command);

    static native byte[] image(long owner, String name);

    static native float[] frame(long owner, float width, float height, float seconds, float[] pointer, boolean still);
}

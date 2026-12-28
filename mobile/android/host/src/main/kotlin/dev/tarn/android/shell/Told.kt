// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

package dev.tarn.android.shell

/** What a field sent the core and has not seen come back: an answer to an earlier letter must not undo the ones typed since. */
internal class Told {
    private val sent = ArrayDeque<String>()

    fun tell(text: String) {
        sent.addLast(text)
    }

    /** Whether the core's [text] is its own and not one it was told. */
    fun news(text: String): Boolean {
        val at = sent.indexOf(text)
        if (at < 0) sent.clear() else repeat(at + 1) { sent.removeFirst() }
        return at < 0
    }

    fun forget() = sent.clear()
}

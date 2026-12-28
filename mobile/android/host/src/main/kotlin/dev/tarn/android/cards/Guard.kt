// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

package dev.tarn.android.cards

import android.view.MotionEvent

/**
 * Holds back an answer that allows something, so nobody can time a touch or lay a window over it.
 * The core refuses early answers as well; this makes the card show it.
 */
internal class Guard(private val clock: () -> Long) {
    private var since = clock()
    private var place: Any? = null
    var overlaid = false
        private set

    fun restart() {
        since = clock()
    }

    fun placed(at: Any): Boolean {
        if (place == at) return false
        place = at
        restart()
        return true
    }

    fun touched(flags: Int) {
        overlaid = covered(flags) || flags and MotionEvent.FLAG_WINDOW_IS_PARTIALLY_OBSCURED != 0
    }

    fun left(waits: Long): Long = (since + waits - clock()).coerceAtLeast(0)

    fun open(waits: Long): Boolean = waits <= 0 || left(waits) == 0L && !overlaid

    companion object {
        fun covered(flags: Int) = flags and MotionEvent.FLAG_WINDOW_IS_OBSCURED != 0
    }
}

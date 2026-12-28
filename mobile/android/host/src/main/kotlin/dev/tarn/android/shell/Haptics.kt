// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

package dev.tarn.android.shell

import android.os.Build
import android.view.HapticFeedbackConstants
import android.view.View

/** Plays the core's kinds of touch feedback; the system's own setting holds for them. */
class Haptics(private val view: View, private val on: () -> Boolean) {
    fun play(kind: String) {
        val newer = Build.VERSION.SDK_INT >= Build.VERSION_CODES.R
        val effect = when (kind) {
            "selection" -> HapticFeedbackConstants.CLOCK_TICK
            "light" -> HapticFeedbackConstants.VIRTUAL_KEY
            "medium" -> HapticFeedbackConstants.LONG_PRESS
            "success" -> if (newer) HapticFeedbackConstants.CONFIRM else HapticFeedbackConstants.CONTEXT_CLICK
            "error" -> if (newer) HapticFeedbackConstants.REJECT else HapticFeedbackConstants.LONG_PRESS
            else -> return
        }
        if (on()) view.performHapticFeedback(effect)
    }
}

// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

package dev.tarn.android.settings

import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.runtime.mutableStateListOf

/** The pages gone through, each with the place it was left at. Never saved: a page's name can hold a site. */
internal class Trail(private val tell: (String?) -> Unit) {
    class Stop(val id: String, var row: String?) {
        val list = LazyListState()
    }

    private val stops = mutableStateListOf<Stop>()

    val top: Stop? get() = stops.lastOrNull()
    val depth: Int get() = stops.size

    fun open(id: String, row: String? = null) {
        stops += Stop(id, row)
        tell(id)
    }

    /** Leaves everything gone through for another section. */
    fun turn(id: String, row: String? = null) {
        stops.clear()
        open(id, row)
    }

    fun back() {
        stops.removeLastOrNull() ?: return
        tell(top?.id)
    }
}

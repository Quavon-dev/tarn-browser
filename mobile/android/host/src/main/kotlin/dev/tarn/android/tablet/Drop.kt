// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

package dev.tarn.android.tablet

import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import dev.tarn.android.phone.command
import org.json.JSONObject

/** Where a dragged tab can go: beside the tab [target], only before it with [first], or to the end of a zone of its [kind]. */
internal data class Drop(val target: String? = null, val kind: String? = null, val folder: Long? = null, val group: Long? = null, val first: Boolean = false, val across: Boolean = false) {
    /** Whether tabs lie side by side there. */
    val tile get() = across || kind == "tile"

    /** Whether this is a page on screen, which a tab can only be taken from. */
    val pane get() = kind == "pane"
}

/** Where a dragged bookmark goes: [place] is before, after or into the row [target], or the top of the list without one. */
internal data class Onto(val target: Long?, val place: String)

internal data class Spot(val drop: Drop, val at: Rect)

/** The spot a dragged tab lands on, [below] or after the tab there where it names one. */
internal data class Landing(val spot: Spot, val below: Boolean) {
    fun call(tab: String): JSONObject = spot.drop.run {
        if (target != null) command("drop", "tab" to tab, "target" to target, "below" to below) else command("drop", "tab" to tab, "kind" to kind, "folder" to folder, "group" to group)
    }
}

/** The smallest of [spots] around [at]. A tab does not land on itself. */
internal fun landing(spots: Collection<Spot>, at: Offset, tab: String, mirrored: Boolean): Landing? {
    val spot = spots.filter { at in it.at && !it.drop.pane }.minByOrNull { it.at.width * it.at.height } ?: return null
    if (spot.drop.target == tab) return null
    val past = if (spot.drop.tile) (at.x > spot.at.center.x) != mirrored else at.y > spot.at.center.y
    return Landing(spot, spot.drop.target != null && !spot.drop.first && past)
}

/** What letting go of a tab over the pages does: the [place] it would take there and the core's [label] for it. */
internal data class Zone(val label: String, val place: Rect)

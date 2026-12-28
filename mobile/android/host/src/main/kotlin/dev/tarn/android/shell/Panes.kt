// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

package dev.tarn.android.shell

import androidx.compose.ui.geometry.Rect

/** The room around the [page], between the [panes] of a split and above each of them for its [name], and how round both are, in dp. */
internal data class Frame(val page: Float, val panes: Float, val corner: Float, val name: Float = 0f)

/** Tarn's own design: a page fills the window. */
internal val FRAME = Frame(0f, 5f, 14f)

/** A split's pane in [room]. Its [place] is left, top, width and height as shares of it; half the [gap] stays free towards a neighbour. */
internal fun pane(place: List<Float>, room: Rect, gap: Float): Rect {
    val (x, y, w, h) = place
    fun inner(share: Float) = if (share < 0.001f || share > 0.999f) 0f else gap / 2
    return Rect(
        room.left + x * room.width + inner(x),
        room.top + y * room.height + inner(y),
        room.left + (x + w) * room.width - inner(x + w),
        room.top + (y + h) * room.height - inner(y + h),
    )
}

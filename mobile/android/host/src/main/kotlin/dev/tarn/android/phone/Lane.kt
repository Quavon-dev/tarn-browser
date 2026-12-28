// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

package dev.tarn.android.phone

import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.lazy.grid.LazyGridState
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.unit.toOffset
import androidx.compose.ui.unit.toSize

/** The card beneath a finger, and whether that lies in its second half. */
internal class Over(val key: String, val ix: Int, val past: Boolean)

/** How the cards lie on the screen, for a tab that is moved among them. */
internal interface Lane {
    val moving: Boolean

    suspend fun show(ix: Int, still: Boolean)

    fun over(at: Offset): Over?

    /** How many cards on the lane goes while the finger rests at [at], near one of its ends. */
    fun side(at: Offset): Int
}

/** The cards in one row across the screen. */
internal class Across(private val list: LazyListState, private val width: () -> Int, private val edge: Float, private val mirrored: Boolean) : Lane {
    override val moving get() = list.isScrollInProgress

    override suspend fun show(ix: Int, still: Boolean) = if (still) list.scrollToItem(ix) else list.animateScrollToItem(ix)

    private fun along(at: Offset) = if (mirrored) width() - at.x else at.x

    override fun over(at: Offset): Over? {
        val info = list.layoutInfo
        val x = along(at) + info.viewportStartOffset
        val item = info.visibleItemsInfo.firstOrNull { x >= it.offset && x < it.offset + it.size } ?: return null
        return Over(item.key as String, item.index, x > item.offset + item.size / 2)
    }

    override fun side(at: Offset) = along(at).let { if (it > width() - edge) 1 else if (it < edge) -1 else 0 }
}

/** The cards in rows of [columns] below each other, [inset] from the sides of what scrolls them. */
internal class Down(private val grid: LazyGridState, private val columns: () -> Int, private val edge: Float, private val inset: Float, private val mirrored: Boolean) : Lane {
    var bounds = Rect.Zero

    override val moving get() = grid.isScrollInProgress

    override suspend fun show(ix: Int, still: Boolean) {
        val info = grid.layoutInfo
        val item = info.visibleItemsInfo.firstOrNull { it.index == ix }
        if (item != null && item.offset.y >= info.viewportStartOffset && item.offset.y + item.size.height <= info.viewportEndOffset) return
        if (still) grid.scrollToItem(ix) else grid.animateScrollToItem(ix, if (item != null && item.offset.y > 0) item.size.height - info.viewportSize.height else 0)
    }

    override fun over(at: Offset): Over? {
        // Where the cards lie, not where they are drawn: one that glides aside must not turn back.
        val within = at - Offset(bounds.left + inset, bounds.top - grid.layoutInfo.viewportStartOffset)
        val item = grid.layoutInfo.visibleItemsInfo.firstOrNull { Rect(it.offset.toOffset(), it.size.toSize()).contains(within) } ?: return null
        val middle = Rect(item.offset.toOffset(), item.size.toSize()).center
        return Over(item.key as String, item.index, if (columns() == 1) within.y > middle.y else (within.x > middle.x) != mirrored)
    }

    override fun side(at: Offset) = if (at.y > bounds.bottom - edge) columns() else if (at.y < bounds.top + edge * 2) -columns() else 0
}

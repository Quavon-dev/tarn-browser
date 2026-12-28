// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

package dev.tarn.android.tablet

import androidx.compose.foundation.Image
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.layout.layout
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import dev.tarn.android.glass.Glass
import dev.tarn.android.glass.glass
import dev.tarn.android.glass.rounded
import dev.tarn.android.phone.Label
import dev.tarn.android.phone.LocalPictures
import dev.tarn.android.phone.presence
import dev.tarn.android.shell.PageStage
import kotlin.math.roundToInt

private val WIDE = 240.dp
private val HIGH = 135.dp

/** The card of the tab a pointer rests on, beside its row in the sidebar or below it on top. */
@Composable
internal fun Peek(stage: PageStage, state: TabletState, carry: Carry) {
    val look = state.phone.look
    val from = state.card?.takeIf { !carry.holds }?.let { card -> carry.spots.values.firstOrNull { it.drop.target == card.tab && !it.drop.first && !it.drop.pane } }
    val shown = presence(from != null, look.still)
    var last by remember { mutableStateOf<Pair<Card, Spot>?>(null) }
    if (from != null) state.card?.let { last = it to from }
    val (card, spot) = last?.takeIf { shown.visible } ?: return
    val glass = remember(look.card, look.light) { Glass.card(look.card, look.light).copy(drop = 6.dp) }
    val picture = LocalPictures.current.named(card.still)
    val mirrored = LocalLayoutDirection.current == LayoutDirection.Rtl
    Column(
        Modifier
            .clearAndSetSemantics {}
            .layout { inner, limits ->
                val placed = inner.measure(limits.copy(minWidth = 0, minHeight = 0))
                val at = beside(spot.at, state.strip != null, placed.width, placed.height, limits.maxWidth, limits.maxHeight, 12.dp.toPx(), mirrored)
                layout(limits.maxWidth, limits.maxHeight) { placed.place(at.left.roundToInt(), at.top.roundToInt()) }
            }
            .graphicsLayer { alpha = shown.value.coerceIn(0f, 1f) }
            .width(WIDE)
            .glass(stage, glass, 22.dp)
            .padding(8.dp),
        Arrangement.spacedBy(3.dp),
    ) {
        if (picture != null) Image(picture, null, Modifier.fillMaxWidth().height(HIGH).clip(rounded(14.dp)), Alignment.TopCenter, ContentScale.Crop)
        Column(Modifier.padding(horizontal = 6.dp, vertical = 5.dp), Arrangement.spacedBy(3.dp)) {
            Label(card.title, 15f, look.text, weight = FontWeight.SemiBold, lines = 2)
            if (card.detail.isNotEmpty()) Label(card.detail, 13f, look.muted)
            card.note?.let { Label(it, 13f, look.muted) }
        }
    }
}

/** Where a card of [wide] by [high] lies for the row at [from]: next to it, or [under] it, and on the screen. */
internal fun beside(from: Rect, under: Boolean, wide: Int, high: Int, width: Int, height: Int, gap: Float, mirrored: Boolean): Rect {
    val left = when {
        under -> from.center.x - wide / 2f
        mirrored -> from.left - gap - wide
        else -> from.right + gap
    }.coerceIn(gap, maxOf(gap, width - gap - wide))
    val top = (if (under) from.bottom + gap else from.top).coerceIn(gap, maxOf(gap, height - gap - high))
    return Rect(left, top, left + wide, top + high)
}

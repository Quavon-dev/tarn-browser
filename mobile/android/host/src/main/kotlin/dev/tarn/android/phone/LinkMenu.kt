// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

package dev.tarn.android.phone

import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.systemBars
import androidx.compose.foundation.layout.wrapContentSize
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.semantics.disabled
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.toggleableState
import androidx.compose.ui.state.ToggleableState
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import dev.tarn.android.cards.Glyph
import dev.tarn.android.glass.Glass
import dev.tarn.android.shell.PageStage

private fun Density.row() = maxOf(TOUCH.toPx(), 30.dp.toPx() * fontScale)

/** So many rows show at most; the last is cut, which says that there are more. */
private const val MOST = 10.5f
private val WIDE = 220.dp

/** Where a menu of [rows] sits: above the control at [from] where there is room, else below it, on the screen either way. */
internal fun Density.menu(screen: IntSize, from: Rect, rows: Float, top: Int = 0, bottom: Int = 0, below: Boolean = false, wide: Dp = WIDE, head: Int = 0): Rect {
    val edge = 12.dp.toPx()
    val gap = 8.dp.toPx()
    val width = minOf(wide.toPx() * maxOf(1f, fontScale * 0.8f), screen.width - 2 * edge)
    val room = Rect(edge, top + edge, screen.width - edge, screen.height - bottom - edge)
    val height = minOf(minOf(rows, MOST) * row() + 2 * gap + head, room.height)
    val left = (from.center.x - width / 2).coerceIn(edge, screen.width - edge - width)
    val above = from.top - gap - height
    val under = from.bottom + gap
    val low = under + height <= room.bottom
    if (below && !low && above < room.top) {
        val after = if (from.right + gap + width <= room.right) from.right + gap else maxOf(edge, from.left - gap - width)
        val aside = from.top.coerceIn(room.top, room.bottom - height)
        return Rect(after, aside, after + width, aside + height)
    }
    val up = if (below) !low else above >= room.top
    val at = (if (up) above else under).coerceIn(room.top, room.bottom - height)
    return Rect(left, at, left + width, at + height)
}

/** What can be done with something, growing out of the control at [from]. A choice with choices of its own shows those in its place; a [head] stays above them. */
@Composable
internal fun LinkMenu(stage: PageStage, look: Look, name: String, items: List<Held>, presence: Presence, from: Rect, corner: Dp, close: () -> Unit, below: Boolean = false, wide: Dp = WIDE, head: (@Composable () -> Unit)? = null, choose: (String) -> Unit) {
    val glass = remember(look.card, look.light) { Glass.card(look.card, look.light).copy(drop = 8.dp) }
    val within = remember { mutableStateListOf<Held>() }
    val shown = within.lastOrNull()?.items ?: items
    val rows by animateFloatAsState((shown.size + within.size.coerceAtMost(1)).toFloat(), motion(look.still), label = "rows")
    val safe = WindowInsets.systemBars
    var high by remember { mutableIntStateOf(0) }
    Grown(stage, glass, name, from, corner, 22.dp, presence, look.still, { if (within.isEmpty()) close() else within.removeAt(within.lastIndex) }, { screen -> menu(screen, from, rows, safe.getTop(this), safe.getBottom(this), below, wide, high) }) {
        if (head != null) Box(Modifier.onSizeChanged { high = it.height }.padding(horizontal = 8.dp).padding(top = 8.dp)) { head() }
        Column(Modifier.padding(top = with(LocalDensity.current) { high.toDp() }).verticalScroll(rememberScrollState()).padding(horizontal = 8.dp, vertical = 8.dp)) {
            within.lastOrNull()?.let { Choice(it.copy(glyph = "chevron-left", items = emptyList()), look, FontWeight.SemiBold) { within.removeAt(within.lastIndex) } }
            for (item in shown) key(item.label, item.id) { Choice(item, look) { if (item.items.isEmpty()) choose(item.id) else within += item } }
        }
    }
}

@Composable
private fun Choice(item: Held, look: Look, weight: FontWeight = FontWeight.Normal, press: () -> Unit) {
    val row = Modifier.fillMaxWidth().height(with(LocalDensity.current) { row().toDp() })
    val ink = look.text
    val ring = item.ring?.invoke()
    Row(
        (if (item.enabled) row.semantics { if (item.checked) toggleableState = ToggleableState.On }.control(look, 14.dp, ring?.label, press = press) else row.alpha(0.4f).semantics { disabled() }).padding(horizontal = 12.dp),
        Arrangement.spacedBy(12.dp),
        Alignment.CenterVertically,
    ) {
        if (item.ring != null) Box(Modifier.size(18.dp).wrapContentSize(unbounded = true)) { Downloads(ring, look, 28.dp, 18.dp, ink) }
        else item.glyph?.let { Glyph(it, 18.dp, ink) }
        Label(item.label, 16f, ink, Modifier.weight(1f), weight)
        if (item.checked) Icon(Icons.CHECK, 18.dp, look.text)
        if (item.items.isNotEmpty()) Icon(Icons.NEXT, 16.dp, look.muted, LocalLayoutDirection.current == LayoutDirection.Rtl)
    }
}

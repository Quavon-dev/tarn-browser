// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

package dev.tarn.android.tablet

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyItemScope
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.layout.boundsInRoot
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.onLongClick
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.unit.dp
import dev.tarn.android.cards.Glyph
import dev.tarn.android.glass.rounded
import dev.tarn.android.phone.Label
import dev.tarn.android.phone.SiteIcon
import dev.tarn.android.phone.TOUCH
import dev.tarn.android.phone.control
import dev.tarn.android.shell.Core

/** The latest chats and the bookmarks, each beneath a header that folds them. */
@Suppress("FunctionName")
internal fun LazyListScope.Lists(core: Core, state: TabletState, carry: Carry, hands: Hands, moves: LazyItemScope.() -> Modifier) {
    for (list in state.side.lists) {
        item("list ${list.on}") { Header(core, state, list, carry, hands, moves()) }
        for (row in list.items) item("row ${row.id}") { Entry(core, state, list, row, carry, hands, moves()) }
    }
}

@Composable
private fun Header(core: Core, state: TabletState, list: Listed, carry: Carry, hands: Hands, modifier: Modifier) {
    val look = state.phone.look
    val marks = list.on == "marks"
    var place by remember { mutableStateOf(Rect.Zero) }
    val menu = { hands.line(list.on, null, list.title, place) }
    val over = marks && carry.onto?.let { it.target == null } == true
    Row(modifier.fillMaxWidth().then(if (marks) Modifier.kept(carry, null) else Modifier).then(if (over) Modifier.taking(state) else Modifier), verticalAlignment = Alignment.CenterVertically) {
        Row(
            Modifier
                .weight(1f)
                .heightIn(min = TOUCH)
                .onGloballyPositioned { place = it.boundsInRoot() }
                .semantics { heading(); stateDescription = if (list.open) "Open" else "Closed" }
                .other(menu)
                .control(look, 12.dp, null, menu, "Menu") { core.call(list.fold) }
                .padding(horizontal = 9.dp),
            Arrangement.spacedBy(6.dp),
            Alignment.CenterVertically,
        ) {
            Name(list.title, 14f, look.muted, Modifier.weight(1f, false), true)
            Glyph(if (list.open) "chevron-down" else "chevron-right", 14.dp, look.muted)
        }
        Tool(list.glyph, list.more.label, look, ink = look.muted) { core.call(list.more.call) }
    }
}

@Composable
private fun Entry(core: Core, state: TabletState, list: Listed, item: Item, carry: Carry, hands: Hands, modifier: Modifier) {
    val look = state.phone.look
    val kept = item.mark != null
    var place by remember { mutableStateOf(Rect.Zero) }
    val onto = carry.onto?.takeIf { kept && it.target == item.mark }
    val menu = { hands.line("mark", item.mark, item.site.title, place) }
    Box(modifier.fillMaxWidth().height(state.step), Alignment.Center) {
        Row(
            Modifier
                .fillMaxWidth()
                .height(state.pill)
                .then(if (kept) Modifier.kept(carry, item) else Modifier)
                .onGloballyPositioned { place = it.boundsInRoot() }
                .then(if (onto?.place == "into") Modifier.taking(state) else Modifier)
                .drawWithContent {
                    drawContent()
                    val at = when (onto?.place) {
                        "before" -> 0f
                        "after" -> size.height
                        else -> return@drawWithContent
                    }
                    val thick = 3.dp.toPx()
                    drawRoundRect(look.accent, Offset(10.dp.toPx(), at - thick / 2), Size(size.width - 20.dp.toPx(), thick), CornerRadius(thick / 2))
                }
                .alpha(if (kept && carry.mark?.mark == item.mark) 0.35f else 1f)
                .semantics {
                    item.open?.let { stateDescription = if (it) "Open" else "Closed" }
                    if (kept) onLongClick("Menu") { menu(); true }
                }
                .control(look, 12.dp, null) { core.call(item.site.command) }
                .padding(start = 9.dp + 14.dp * item.depth, end = 9.dp),
            Arrangement.spacedBy(12.dp),
            Alignment.CenterVertically,
        ) {
            if (item.site.icon != null) SiteIcon(item.site, 20.dp, 5.dp, look)
            else Box(Modifier.size(20.dp), Alignment.Center) { Glyph(item.site.glyph ?: list.glyph, 18.dp, look.muted) }
            Name(item.site.title, 15f, look.text, Modifier.weight(1f))
            if (item.site.detail.isNotEmpty()) Label(item.site.detail, 13f, look.muted)
        }
    }
}

/** The mark of a row that takes what is in the hand. */
@Composable
internal fun Modifier.taking(state: TabletState): Modifier {
    val (accent, shape) = state.phone.look.accent to rounded(12.dp)
    return background(accent.copy(alpha = 0.16f), shape).border(2.dp, accent, shape)
}

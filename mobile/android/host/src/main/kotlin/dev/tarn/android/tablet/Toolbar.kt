// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

package dev.tarn.android.tablet

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.WindowInsetsSides
import androidx.compose.foundation.layout.displayCutout
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.only
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.systemBars
import androidx.compose.foundation.layout.union
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.Layout
import androidx.compose.ui.layout.boundsInRoot
import androidx.compose.ui.layout.layout
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.semantics.isTraversalGroup
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.dp
import dev.tarn.android.glass.Glass
import dev.tarn.android.glass.glass
import dev.tarn.android.phone.Presence
import dev.tarn.android.phone.TOUCH
import dev.tarn.android.phone.control
import dev.tarn.android.shell.Core
import dev.tarn.android.shell.PageStage

/** How tall the bar above the page is without tabs. */
internal val TabletState.toolbar get() = if (style.slim) 58.dp else 68.dp
internal val STRIP = 44.dp
private val PILL = 38.dp
private val WIDEST = 240.dp
private val NARROWEST = 120.dp
private val ADDRESS = 600.dp

/** The page's controls over the page, which begins below them, and the tabs in a row where they lie on top. [beside]: what the sidebar covers. */
@Composable
internal fun BoxScope.Toolbar(stage: PageStage, core: Core, state: TabletState, carry: Carry, hands: Hands, shown: Presence, beside: () -> Int, tall: (Int) -> Unit) {
    val look = state.phone.look
    val glass = remember(look.bar, look.light) { Glass.bar(look.bar, look.light) }
    Column(
        Modifier
            .align(Alignment.TopCenter)
            .offset { IntOffset(0, ((shown.value - 1f) * (EDGE + state.toolbar + STRIP + 48.dp).toPx()).toInt()) }
            .windowInsetsPadding(WindowInsets.systemBars.union(WindowInsets.displayCutout).only(WindowInsetsSides.Horizontal + WindowInsetsSides.Top))
            .layout { inner, limits ->
                val lead = beside().coerceIn(0, limits.maxWidth)
                val placed = inner.measure(limits.copy(minWidth = 0, maxWidth = limits.maxWidth - lead))
                layout(limits.maxWidth, placed.height) { placed.placeRelative(lead, 0) }
            }
            .padding(EDGE)
            .fillMaxWidth()
            .onSizeChanged { tall(it.height) }
            .glass(stage, glass, 22.dp)
            .pointerInput(Unit) { }
            .readsFirst()
            .padding(horizontal = 5.dp),
    ) {
        state.strip?.let { Tabs(core, state, it, carry, hands) }
        Middle(
            Modifier.fillMaxWidth().heightIn(min = if (state.strip == null) state.toolbar else TOUCH).padding(bottom = if (state.strip == null) 0.dp else 3.dp),
            {
                if (!state.layout.sidebar) SideTool(core, state)
                Moves(core, state, hands)
            },
            { AddressPill(state, hands, Modifier.fillMaxWidth(), true) },
        ) {
            if (state.strip == null) Tool("plus", "New Tab", look) { core.call("newTab") }
            if (!state.layout.sidebar) {
                Saves(state, look.text, hands)
                Tool("person", "Profile and Settings", look) { hands.show("settings") }
            }
            if (state.strip != null) SpaceDots(core, state, hands, Modifier.padding(horizontal = 12.dp))
        }
    }
}

/** [middle] in the centre of the row, moved aside only where the sides leave no room for it there. */
@Composable
private fun Middle(modifier: Modifier, start: @Composable () -> Unit, middle: @Composable () -> Unit, end: @Composable () -> Unit) = Layout(
    { Row(content = { start() }); Box { middle() }; Row(verticalAlignment = Alignment.CenterVertically) { end() } },
    modifier,
) { (start, middle, end), limits ->
    val free = limits.copy(minWidth = 0, minHeight = 0)
    val (first, last) = start.measure(free) to end.measure(free)
    val gap = 8.dp.roundToPx()
    val room = (limits.maxWidth - first.width - last.width - 2 * gap).coerceAtLeast(0)
    val centre = middle.measure(free.copy(maxWidth = minOf(room, ADDRESS.roundToPx())))
    val height = maxOf(limits.minHeight, first.height, last.height, centre.height)
    layout(limits.maxWidth, height) {
        first.placeRelative(0, (height - first.height) / 2)
        last.placeRelative(limits.maxWidth - last.width, (height - last.height) / 2)
        val least = first.width + gap
        centre.placeRelative(((limits.maxWidth - centre.width) / 2).coerceIn(least, maxOf(least, limits.maxWidth - last.width - gap - centre.width)), (height - centre.height) / 2)
    }
}

/** The kept tabs as icons, then the others as wide as there is room for, then the button for a new one. */
@Composable
private fun Tabs(core: Core, state: TabletState, strip: Strip, carry: Carry, hands: Hands) {
    val list = rememberLazyListState()
    val front = strip.tabs.indexOfFirst { state.phone.tab in it }
    LaunchedEffect(front, strip.tabs.size) {
        val shown = list.layoutInfo
        val whole = shown.visibleItemsInfo.any { it.index == front && it.offset >= 0 && it.offset + it.size <= shown.viewportEndOffset }
        if (front >= 0 && !whole) list.animateScrollToItem(front)
    }
    Row(Modifier.fillMaxWidth().padding(top = 3.dp).height(STRIP).carries(carry, hands.tab).semantics { isTraversalGroup = true }, verticalAlignment = Alignment.CenterVertically) {
        for (id in strip.pinned) Kept(core, state, id, carry, hands)
        val kinds = strip.tabs
        BoxWithConstraints(Modifier.weight(1f, false)) {
            val each = ((maxWidth - TOUCH) / kinds.sumOf { it.size }.coerceAtLeast(1)).coerceIn(NARROWEST, WIDEST)
            Row(verticalAlignment = Alignment.CenterVertically) {
                LazyRow(Modifier.weight(1f, false).spot(carry, "end", Drop(kind = "tab", across = true)), list) {
                    for (ids in kinds) item(ids.joinToString()) {
                        Cell(core, state, ids, carry, hands, ids == kinds.last(), Modifier.animateItem(glide(state.phone.look.still), glide(state.phone.look.still), glide(state.phone.look.still)).width(each * ids.size))
                    }
                }
                Tool("plus", "New Tab", state.phone.look) { core.call("newTab") }
            }
        }
    }
}

@Composable
private fun Cell(core: Core, state: TabletState, ids: List<String>, carry: Carry, hands: Hands, last: Boolean, modifier: Modifier) =
    Box(modifier.height(STRIP).padding(horizontal = 2.dp), Alignment.Center) {
        Row(Modifier.fillMaxWidth().height(PILL).then(if (state.phone.tab in ids) Modifier.raised(state, PILL / 2) else Modifier), verticalAlignment = Alignment.CenterVertically) {
            ids.forEachIndexed { at, id ->
                if (at > 0) Seam(state.phone.look)
                TabCell(core, state, id, 0, ids.size > 1, "tab", carry, hands, last && at == ids.lastIndex, Modifier.weight(1f), true)
            }
        }
    }

@Composable
private fun Kept(core: Core, state: TabletState, id: String, carry: Carry, hands: Hands) {
    var place by remember { mutableStateOf(Rect.Zero) }
    val look = state.phone.look
    val tab = state.tabs[id] ?: return
    val front = id == state.phone.tab
    Box(
        Modifier
            .width(STRIP)
            .height(STRIP)
            .spot(carry, "tab $id", Drop(id, "tile"))
            .landing(carry, look, id)
            .padding(3.dp)
            .alpha(if (carry.tab == id) 0.35f else 1f)
            .then(if (front) Modifier.raised(state, TAB) else Modifier)
            .onGloballyPositioned { place = it.boundsInRoot() }
            .rests(core, id)
            .tabbed(core, state, tab, front) { hands.tab(id, place) }
            .control(look, TAB, null) { core.call(tab.site.command) },
        Alignment.Center,
    ) {
        TabIcon(tab, state)
        if (tab.unread) Unread(look, Modifier.align(Alignment.TopEnd).padding(5.dp))
    }
}

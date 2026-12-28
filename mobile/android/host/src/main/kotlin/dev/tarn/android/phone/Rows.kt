// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

package dev.tarn.android.phone

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.layout.boundsInRoot
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.semantics.CustomAccessibilityAction
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.customActions
import androidx.compose.ui.semantics.onLongClick
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import dev.tarn.android.glass.Finish
import dev.tarn.android.glass.rounded
import dev.tarn.android.shell.Core
import dev.tarn.android.shell.startsReader
import org.json.JSONArray

internal val TILE_CARD = 18.dp
private val ROW = 16.dp

/** What is done with a card of the overview, however it is drawn. */
internal class Dealing(val core: Core, val deck: Deck, val open: (Tab) -> Unit, val menu: (Tab, Rect) -> Unit, val around: Around) {
    fun press(card: Card) = if (card.stack) core.call("group", "id" to card.cluster!!.id, "collapsed" to false).let {} else open(card.tab)

    fun hold(card: Card, from: Rect) = if (card.stack) around.ask(clusterMenu(core, card.cluster!!, from)) else menu(card.tab, from)

    fun close(card: Card) = if (card.stack) core.call("closeGroup", "id" to card.cluster!!.id) else core.call("close", "tab" to card.tab.id)
}

internal val Card.closes get() = if (stack) "Close Group" else tab.closes

/** What a card is and does for a screen reader. */
@Composable
internal fun Modifier.speaks(card: Card, dealing: Dealing, place: () -> Rect) = then(if (card.tabs.any { it.id == dealing.deck.active }) Modifier.startsReader() else Modifier).semantics {
    contentDescription = if (card.stack) card.cluster!!.spoken else card.tab.spoken
    selected = !card.stack && card.tab.id == dealing.deck.active
    onLongClick(HOLD) {
        dealing.hold(card, place())
        true
    }
    if (card.stack) customActions = listOf(does("Close Group") { dealing.close(card) })
}.then(if (card.stack) Modifier else Modifier.acts(dealing.core, card.tab.id, dealing.deck))

/** What the core offers for [tab] to those who cannot drag it, asked anew when [among] changes. */
@Composable
internal fun Modifier.acts(core: Core, tab: String, among: Any?): Modifier {
    var acts by remember { mutableStateOf(emptyList<CustomAccessibilityAction>()) }
    LaunchedEffect(core.assisted, tab, among) {
        acts = if (core.assisted) (core.call("tabActs", "tab" to tab) as? JSONArray).objects().map { act -> does(act.getString("label")) { core.call(act.getJSONObject("call")) } } else emptyList()
    }
    return if (acts.isEmpty()) this else semantics { customActions = acts }
}

/** A card of the grid, or with [line] one of the list; [slot] marks the place of a lifted tab. */
@Composable
internal fun Small(card: Card, line: Boolean, slot: Boolean, dealing: Dealing, look: Look, places: Places, modifier: Modifier) {
    DisposableEffect(card.key) { onDispose { places.remove(card.key) } }
    fun place() = places[card.key] ?: Rect.Zero
    val placed = Modifier.onGloballyPositioned { places[card.key] = it.boundsInRoot() }
    if (line) Line(card, slot, dealing, look, modifier.then(placed), ::place) else Page(card, slot, dealing, look, modifier, placed, ::place)
}

@Composable
private fun Line(card: Card, slot: Boolean, dealing: Dealing, look: Look, modifier: Modifier, place: () -> Rect) {
    val shape = rounded(ROW)
    if (slot) return Box(modifier.fillMaxWidth().heightIn(min = 60.dp).slot(look, ROW))
    val front = !card.stack && card.tab.id == dealing.deck.active
    Row(modifier.fillMaxWidth().heightIn(min = 60.dp).background(if (front) look.accent.copy(alpha = 0.24f) else look.field, shape), verticalAlignment = Alignment.CenterVertically) {
        Row(
            Modifier.weight(1f).heightIn(min = 60.dp).speaks(card, dealing, place).control(look, ROW, null) { dealing.press(card) }.padding(start = 12.dp, top = 6.dp, bottom = 6.dp),
            Arrangement.spacedBy(13.dp),
            Alignment.CenterVertically,
        ) {
            if (card.stack) Box(Modifier.size(34.dp), Alignment.Center) { ClusterMark(card.cluster!!, 24.dp, look) } else SiteIcon(card.tab.site, 34.dp, 9.dp, look)
            Column(Modifier.weight(1f).clearAndSetSemantics {}) {
                Label(if (card.stack) card.cluster!!.name else card.tab.title, 15.5f, look.text, weight = FontWeight.Medium)
                Under(card, look)
            }
            if (!card.stack) Signs(card.tab, look)
        }
        Closes(card, dealing, look, 0.dp)
    }
}

/** The second line of a row: how many tabs a group has, or a tab's site and the group it is in. */
@Composable
private fun Under(card: Card, look: Look) = Row(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalAlignment = Alignment.CenterVertically) {
    val host = card.tab.host.takeIf { it != card.tab.title }.orEmpty()
    if (card.stack) Label("${card.of} tabs", 13f, look.muted)
    else if (host.isNotEmpty()) SiteName(host, 13f, look.muted, Modifier.weight(1f, fill = false), family = Finish.family)
    if (!card.stack && card.cluster != null) {
        ClusterMark(card.cluster, 13.dp, look)
        Label(card.cluster.name, 13f, look.muted, Modifier.weight(1f, fill = false))
    }
}

@Composable
private fun Page(card: Card, slot: Boolean, dealing: Dealing, look: Look, modifier: Modifier, placed: Modifier, place: () -> Rect) = Column(modifier.fillMaxWidth()) {
    val shape = rounded(TILE_CARD)
    Row(Modifier.fillMaxWidth().then(if (slot) Modifier.clearAndSetSemantics {}.graphicsLayer { alpha = 0f } else Modifier).padding(start = 4.dp), verticalAlignment = Alignment.CenterVertically) {
        Row(Modifier.weight(1f).clearAndSetSemantics {}, Arrangement.spacedBy(7.dp), Alignment.CenterVertically) {
            if (card.cluster != null) ClusterMark(card.cluster, 17.dp, look) else SiteIcon(card.tab.site, 17.dp, 4.dp, look)
            Label(if (card.stack) card.cluster!!.name else card.tab.title, 13.5f, look.text, Modifier.weight(1f, fill = false), FontWeight.SemiBold)
        }
        Closes(card, dealing, look, 10.dp)
    }
    Box(Modifier.fillMaxWidth().aspectRatio(WIDE).then(placed)) {
        if (slot) return@Box Box(Modifier.fillMaxSize().slot(look, TILE_CARD))
        if (card.stack) for ((ix, turn) in listOf(5f, 2.5f).withIndex()) {
            Box(Modifier.fillMaxSize().graphicsLayer { rotationZ = turn }.shadow(4.dp, shape).background(look.page.copy(alpha = 1f), shape)) { card.tabs.getOrNull(2 - ix)?.let { Picture(it, look, Modifier.fillMaxSize().clip(shape)) } }
        }
        Box(Modifier.fillMaxSize().speaks(card, dealing, place).control(look, TILE_CARD, null) { dealing.press(card) }.shadow(8.dp, shape)) {
            Picture(card.tab, look, Modifier.fillMaxSize().clip(shape).then(if (card.tab.id == dealing.deck.active) Modifier.edged(look.accent, 2.dp, TILE_CARD) else Modifier.edged(look, TILE_CARD)))
            val signs = card.tab.run { unread || muted || asleep || kind == PINNED }
            if (signs && !card.stack) Row(
                Modifier.align(Alignment.BottomEnd).padding(8.dp).background(look.page.copy(alpha = 1f), rounded(11.dp)).padding(horizontal = 7.dp, vertical = 4.dp),
                Arrangement.spacedBy(6.dp),
                Alignment.CenterVertically,
            ) { Signs(card.tab, look) }
        }
    }
}

private const val WIDE = 0.86f

@Composable
private fun Closes(card: Card, dealing: Dealing, look: Look, out: Dp) =
    Box(Modifier.size(TOUCH).offset(x = out).control(look, 24.dp, card.closes) { dealing.close(card) }, Alignment.Center) { Icon(Icons.CLOSE, 15.dp, look.text) }

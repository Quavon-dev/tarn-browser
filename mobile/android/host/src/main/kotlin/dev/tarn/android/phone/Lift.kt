// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

package dev.tarn.android.phone

import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.composed
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.input.pointer.PointerEventPass
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.layout
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.util.lerp
import dev.tarn.android.glass.rounded
import dev.tarn.android.shell.Core
import kotlin.math.roundToInt
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.collectLatest
import kotlinx.coroutines.launch

internal const val SLOT = "slot"
internal const val PIN = "pin"

private const val TILT = -2f
private const val SETTLED = 420L
private val STRIP = 44.dp
private val REACH = 64.dp

/** The tab a finger holds, from the moment it is held until it has landed. */
internal class Lifted(val tab: Tab, val from: Rect, start: Offset) {
    var at by mutableStateOf(start)
    var spot by mutableStateOf<Spot?>(null)
    var moves by mutableStateOf(false)
    var to by mutableStateOf<Rect?>(null)
    val progress = Animatable(0f)
}

internal class Lift {
    var held by mutableStateOf<Lifted?>(null)

    /** Whether the held tab is on its way, so the places to land show. */
    val shows get() = held.let { it != null && it.moves && it.to == null }
}

/**
 * Lifts a tab that is held, lets it follow the finger and lands it where it is let go. One that
 * was not moved asks for its [menu], as a collapsed group does at once.
 */
internal fun Modifier.lifts(lift: Lift, deck: Deck, cards: List<Card>, places: Places, lane: Lane, still: Boolean, mirrored: Boolean, core: Core, menu: (Card, Rect) -> Unit) = composed {
    val now by rememberUpdatedState(Triple(deck, cards, menu))
    val scope = rememberCoroutineScope()
    val haptics = LocalHapticFeedback.current

    fun land(held: Lifted) {
        val (deck, cards) = now
        val card = cards.firstOrNull { it.key == held.tab.id }
        val drop = held.spot.takeIf { it !is Spot.Beside || moved(cards, held.tab, it) != cards }?.let { deck.drop(held.tab, it) }
        held.to = when (held.spot) {
            is Spot.Favourite -> places[SLOT]
            Spot.Pin -> places[PIN]
            else -> card?.let { places[it.key] }
        } ?: held.from
        if (drop != null) core.call(drop.call)
        scope.launch {
            held.progress.animateTo(0f, motion(still))
            if (lift.held == held) lift.held = null
        }
    }

    LaunchedEffect(lift.held, lane) {
        val held = lift.held ?: return@LaunchedEffect
        launch { held.progress.animateTo(1f, motion(still)) }
        snapshotFlow { held.spot }.collectLatest { spot ->
            if (spot !is Spot.Beside) return@collectLatest
            delay(if (still) 0 else SETTLED / 3)
            val shown = moved(now.second, held.tab, spot)
            val at = shown.indexOfFirst { it.key == held.tab.id }
            if (at < 0 || held.to != null) return@collectLatest
            lane.show(at, still)
            delay(SETTLED)
            val on = lane.side(held.at).takeIf { it != 0 } ?: return@collectLatest
            val next = shown[(at + on).coerceIn(shown.indices)].takeIf { it.key != held.tab.id } ?: return@collectLatest
            if (held.to == null) held.spot = Spot.Beside(next.key, on > 0)
        }
    }
    pointerInput(lift, places, lane, still, mirrored) {
        fun aim(held: Lifted) {
            val (deck, cards) = now
            val slot = places[SLOT]
            if (slot != null && held.at.y < slot.bottom + REACH.toPx()) {
                val pin = places[PIN]
                val rest = deck.tiles.filter { it.id != held.tab.id }.mapNotNull { places[places.tile(it.id)] }
                held.spot = if (pin != null && (if (mirrored) held.at.x < pin.right + 4.dp.toPx() else held.at.x > pin.left - 4.dp.toPx())) Spot.Pin else Spot.Favourite(favourite(held.at.x, rest, mirrored))
                return
            }
            if (lane.moving) return
            val over = lane.over(held.at) ?: return
            if (over.key == held.tab.id) {
                if (held.spot !is Spot.Beside) held.spot = null
                return
            }
            val shown = moved(cards, held.tab, held.spot)
            val from = shown.indexOfFirst { it.key == held.tab.id }
            held.spot = Spot.Beside(over.key, if (from >= 0) over.ix > from else over.past)
        }
        awaitEachGesture {
            val down = awaitFirstDown(false, PointerEventPass.Initial)
            if (lift.held != null) return@awaitEachGesture
            val steady = withTimeoutOrNull(viewConfiguration.longPressTimeoutMillis) {
                while (true) {
                    val change = awaitPointerEvent(PointerEventPass.Initial).changes.let { all -> all.singleOrNull { it.id == down.id && it.pressed } }
                    if (change == null || (change.position - down.position).getDistance() > viewConfiguration.touchSlop) return@withTimeoutOrNull
                }
            } == null
            if (!steady || lane.moving) return@awaitEachGesture
            val (deck, cards, menu) = now
            fun under(key: String) = places[key]?.takeIf { it.contains(down.position) }
            val (card, from) = deck.tiles.firstNotNullOfOrNull { tile -> under(places.tile(tile.id))?.let { Card(listOf(tile), null, 0, 1) to it } }
                ?: cards.firstNotNullOfOrNull { card -> under(card.key)?.let { card to it } }
                ?: return@awaitEachGesture
            haptics.performHapticFeedback(HapticFeedbackType.LongPress)
            if (card.stack) {
                menu(card, from)
                do {
                    val event = awaitPointerEvent(PointerEventPass.Initial)
                    event.changes.forEach { it.consume() }
                } while (event.changes.any { it.pressed })
                return@awaitEachGesture
            }
            val tab = card.tab
            val held = Lifted(tab, from, down.position)
            lift.held = held
            var landed = false
            try {
                while (true) {
                    val event = awaitPointerEvent(PointerEventPass.Initial)
                    val change = event.changes.firstOrNull { it.id == down.id } ?: break
                    event.changes.forEach { it.consume() }
                    if (!held.moves && (change.position - down.position).getDistance() > viewConfiguration.touchSlop) held.moves = true
                    held.at = change.position
                    if (held.moves) aim(held)
                    if (change.pressed) continue
                    landed = true
                    land(held)
                    if (!held.moves) menu(card, from)
                    break
                }
            } finally {
                if (!landed) lift.held = null
            }
        }
    }
}

/** The lifted tab under the finger, tilted: a small card, and only its title over the favourites. */
@Composable
internal fun Held(lift: Lift, places: Places, look: Look) {
    val held = lift.held ?: return
    if (!held.moves) return
    val strip by animateFloatAsState(if (held.spot is Spot.Favourite || held.spot == Spot.Pin) 1f else 0f, motion(look.still), label = "strip")
    val shape = rounded(14.dp)
    Box(Modifier.fillMaxSize().clearAndSetSemantics {}) {
        Column(
            Modifier
                .layout { inner, limits ->
                    val wide = 176.dp.toPx()
                    val high = lerp(224.dp.toPx(), STRIP.toPx(), strip)
                    val grip = lerp(high * 0.7f, 8.dp.toPx(), strip)
                    val out = lerp(wide / 3, -8.dp.toPx(), strip.coerceIn(0f, 1f))
                    val left = (held.at.x - wide / 2).coerceIn(-out, limits.maxWidth - wide + out)
                    val under = places[SLOT]?.let { it.bottom + 3.dp.toPx() } ?: 0f
                    val top = (held.at.y - grip).let { lerp(it, maxOf(it, under), strip) }
                    val up = Rect(left, top, left + wide, top + high)
                    val now = if (look.still) up else between(held.to ?: held.from, up, held.progress.value)
                    val placed = inner.measure(Constraints.fixed(now.width.roundToInt(), now.height.roundToInt()))
                    layout(limits.maxWidth, limits.maxHeight) { placed.place(now.left.roundToInt(), now.top.roundToInt()) }
                }
                .graphicsLayer {
                    alpha = if (held.to != null || look.still) part(held.progress.value, 0f, 0.6f) else 1f
                    rotationZ = TILT * held.progress.value
                    shadowElevation = 18.dp.toPx()
                    this.shape = shape
                    clip = true
                }
                .background(look.page.copy(alpha = 1f))
                .edged(look, 14.dp),
        ) {
            Row(Modifier.fillMaxWidth().height(STRIP).padding(horizontal = 11.dp), Arrangement.spacedBy(10.dp), Alignment.CenterVertically) {
                SiteIcon(held.tab.site, 20.dp, 5.dp, look)
                Label(held.tab.title, 14.5f, look.text, Modifier.weight(1f), FontWeight.SemiBold)
            }
            Picture(held.tab, look, Modifier.fillMaxWidth().weight(1f))
        }
    }
}

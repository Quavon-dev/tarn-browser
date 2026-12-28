// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

package dev.tarn.android.tablet

import android.os.SystemClock
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.awaitLongPressOrCancellation
import androidx.compose.foundation.gestures.awaitTouchSlopOrCancellation
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.padding
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.composed
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.compositeOver
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.input.pointer.PointerEventPass
import androidx.compose.ui.input.pointer.PointerType
import androidx.compose.ui.input.pointer.isSecondaryPressed
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.LayoutCoordinates
import androidx.compose.ui.layout.boundsInRoot
import androidx.compose.ui.layout.layout
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import dev.tarn.android.glass.rounded
import dev.tarn.android.phone.Look
import dev.tarn.android.phone.Site
import dev.tarn.android.phone.SiteIcon
import dev.tarn.android.phone.between
import dev.tarn.android.phone.command
import dev.tarn.android.phone.presence
import dev.tarn.android.shell.Core
import dev.tarn.android.shell.pane
import kotlin.math.roundToInt
import org.json.JSONObject

private const val TILT = 2f
private const val BETWEEN_MS = 80
private const val SPLIT = "split"

/** The tab in the hand, and where it may go. Places are those of the root. */
internal class Carry(private val core: Core) {
    val spots = HashMap<Any, Spot>()
    var tab by mutableStateOf<String?>(null)
        private set
    var over by mutableStateOf<Landing?>(null)
        private set
    var zone by mutableStateOf<Zone?>(null)
        private set
    var at by mutableStateOf(Offset.Zero)
        private set
    var home = Rect.Zero
        private set

    /** The bookmark in the hand, and the rows it can go to; that of the header is null. */
    var mark by mutableStateOf<Item?>(null)
        private set
    var onto by mutableStateOf<Onto?>(null)
        private set
    private var told: String? = null
    private var left = 0L
    val marks = HashMap<Long?, Pair<Item?, Rect>>()
    val holds get() = tab != null || mark != null

    /** Whether what is in the hand is over a place it can go to. */
    val lands get() = over != null || onto != null

    /** Where the pages lie, on which a tab can be let go. */
    var room = Rect.Zero

    /** The tab whose row or tile is at [point]. */
    fun tabAt(point: Offset) = spots.values.filter { it.drop.target != null && !it.drop.first && point in it.at }.minByOrNull { it.at.width * it.at.height }

    fun lift(spot: Spot, point: Offset) {
        home = spot.at
        at = point
        tab = spot.drop.target
    }

    fun markAt(point: Offset) = marks.values.firstOrNull { (item, at) -> item != null && point in at }

    fun lift(item: Item, from: Rect, point: Offset) {
        home = from
        at = point
        mark = item
    }

    private fun placed(act: String, item: Item, target: Long?, share: Float) =
        core.call("sidebarCommand", "on" to "mark", "act" to act, "id" to item.mark, "target" to target, "share" to share)

    private fun aim(item: Item): Triple<Long?, Float, Rect>? =
        marks.entries.firstOrNull { (id, row) -> id != item.mark && at in row.second }?.let { (id, row) -> Triple(id, (at.y - row.second.top) / row.second.height, row.second) }

    fun move(point: Offset, mirrored: Boolean) {
        at = point
        mark?.let { item ->
            val had = onto != null
            val aim = aim(item)
            onto = aim?.let { (target, share) -> (placed("over", item, target, share) as? String)?.let { Onto(target, it) } }
            if (had && aim == null) tell(null)
            return
        }
        over = tab?.let { landing(spots.values, point, it, mirrored) }
        val split = tab?.takeIf { over == null && point in room }
        val drop = tab?.let { over?.call(it) }
        val now = SystemClock.uptimeMillis()
        if (split != null) told = SPLIT
        else if (drop != null && drop.toString() != told) tell(drop)
        else if (drop == null && told != null && left > 0 && now - left >= BETWEEN_MS) tell(null)
        left = if (drop != null || split != null || told == null) 0 else if (left == 0L) now else left
        zone = split?.let { core.call(onto("over", it, point)) as? JSONObject }?.let { Zone(it.getString("label"), pane(shares(it.getJSONArray("place")), room, 0f)) }
    }

    /** The core taps when what is in the hand comes over somewhere new. */
    private fun tell(drop: JSONObject?) {
        told = drop?.toString()
        core.call("dragOver", "drop" to drop)
    }

    private fun onto(act: String, tab: String, point: Offset) =
        command("split", "act" to act, "tab" to tab, "x" to (point.x - room.left) / room.width, "y" to (point.y - room.top) / room.height)

    /** Lets go; the picture of the tab returns to where it now belongs. */
    fun end(landed: Boolean) {
        mark?.let { item ->
            val aim = aim(item).takeIf { landed && onto != null }
            mark = null
            onto = null
            if (aim == null) return tell(null)
            home = aim.third
            placed("drop", item, aim.first, aim.second)
            return
        }
        if (told != null) tell(null)
        left = 0
        val (moved, spot, place) = Triple(tab.takeIf { landed }, over, zone)
        spot?.takeIf { landed }?.let { home = it.spot.at }
        place?.takeIf { landed }?.let { home = Rect(it.place.center, home.height / 2) }
        tab = null
        over = null
        zone = null
        if (moved != null) (spot?.call(moved) ?: place?.let { onto("drop", moved, at) })?.let(core::call)
    }
}

/** Makes this the place of [drop], with the [gap] around it, so nothing lies between neighbours. */
internal fun Modifier.spot(carry: Carry, key: Any, drop: Drop, gap: Dp = 0.dp) = composed {
    val around = with(LocalDensity.current) { gap.toPx() }
    val now = rememberUpdatedState(drop)
    DisposableEffect(carry, key) { onDispose { carry.spots.remove(key) } }
    onGloballyPositioned { carry.spots[key] = Spot(now.value, it.boundsInRoot().inflate(around)) }
}

/** Makes this the place of the bookmark [item], or of the header above them all. */
internal fun Modifier.kept(carry: Carry, item: Item?) = composed {
    DisposableEffect(carry, item?.mark) { onDispose { carry.marks.remove(item?.mark) } }
    onGloballyPositioned { carry.marks[item?.mark] = item to it.boundsInRoot() }
}

/**
 * Picks up the tab or bookmark under a held finger, or under a mouse that drags it, and drops it.
 * One let go where it was, or one under a mouse's other button, opens its [menu].
 */
internal fun Modifier.carries(carry: Carry, menu: (String, Rect) -> Unit, marked: (Item, Rect) -> Unit = { _, _ -> }) = composed {
    val mirrored = LocalLayoutDirection.current == LayoutDirection.Rtl
    val haptic = LocalHapticFeedback.current
    val menus = rememberUpdatedState(menu)
    val others = rememberUpdatedState(marked)
    val place = remember { arrayOfNulls<LayoutCoordinates>(1) }
    onGloballyPositioned { place[0] = it }.pointerInput(carry, mirrored) {
        fun root(at: Offset) = place[0]?.takeIf { it.isAttached }?.localToRoot(at) ?: at
        awaitEachGesture {
            val down = awaitFirstDown(false, PointerEventPass.Initial)
            val spot = carry.tabAt(root(down.position))
            val tab = spot?.drop?.target
            val (item, from) = if (tab == null) carry.markAt(root(down.position)) ?: return@awaitEachGesture else null to spot.at
            val opens = { if (tab != null) menus.value(tab, from) else item?.let { others.value(it, from) } }
            val mouse = down.type == PointerType.Mouse
            if (mouse && currentEvent.buttons.isSecondaryPressed) {
                down.consume()
                opens()
                return@awaitEachGesture
            }
            // The row's own press takes the same event on its way up, which would count as a cancelled hold.
            awaitPointerEvent()
            val held = if (mouse) awaitTouchSlopOrCancellation(down.id) { change, _ -> change.consume() } else awaitLongPressOrCancellation(down.id)
            if (held == null) return@awaitEachGesture
            haptic.performHapticFeedback(HapticFeedbackType.LongPress)
            if (item != null) carry.lift(item, from, root(held.position)) else if (spot != null) carry.lift(spot, root(held.position))
            var moved = mouse
            var landed = false
            try {
                while (true) {
                    val change = awaitPointerEvent(PointerEventPass.Initial).changes.firstOrNull { it.id == down.id } ?: break
                    if ((change.position - held.position).getDistance() > viewConfiguration.touchSlop) moved = true
                    change.consume()
                    if (moved) carry.move(root(change.position), mirrored)
                    if (!change.pressed) {
                        landed = moved
                        break
                    }
                }
            } finally {
                carry.end(landed)
            }
            if (!moved) opens()
        }
    }
}

/** The line where the tab in the hand would go, before or after what this shows. */
internal fun Modifier.landing(carry: Carry, look: Look, tab: String, last: Boolean = false) = drawWithContent {
    drawContent()
    val over = carry.over ?: return@drawWithContent
    val drop = over.spot.drop
    val end = last && drop.target == null && drop.copy(across = false) == Drop(kind = "tab")
    if (drop.target != tab && !end || drop.first) return@drawWithContent
    val after = over.below || end
    val thick = 3.dp.toPx()
    val round = CornerRadius(thick / 2)
    if (drop.tile) {
        val right = after != (layoutDirection == LayoutDirection.Rtl)
        drawRoundRect(look.accent, Offset(if (right) size.width - thick / 2 else -thick / 2, 4.dp.toPx()), Size(thick, size.height - 8.dp.toPx()), round)
    } else drawRoundRect(look.accent, Offset(10.dp.toPx(), if (after) size.height - thick / 2 else -thick / 2), Size(size.width - 20.dp.toPx(), thick), round)
}

private fun Density.lifted(at: Offset, mirrored: Boolean): Rect {
    val size = Size(168.dp.toPx(), 40.dp.toPx())
    val left = if (mirrored) at.x - size.width * 0.3f else at.x - size.width * 0.7f
    return Rect(Offset(left, at.y - size.height * 0.6f), size)
}

/** The tab in the hand: lifted out of its row and tilted a little, and laid back when let go. */
@Composable
internal fun Lifted(carry: Carry, state: TabletState) {
    val look = state.phone.look
    val shown = presence(carry.holds, look.still)
    var last by remember { mutableStateOf<Site?>(null) }
    (carry.mark?.site ?: carry.tab?.let { state.tabs[it]?.site })?.let { last = it }
    if (!shown.visible) return
    val site = last ?: return
    val mirrored = LocalLayoutDirection.current == LayoutDirection.Rtl
    val shape = rounded(12.dp)
    Row(
        Modifier
            .clearAndSetSemantics {}
            .layout { inner, limits ->
                val place = between(carry.home, lifted(carry.at, mirrored), if (look.still) 1f else shown.value)
                val placed = inner.measure(Constraints.fixed(place.width.roundToInt(), place.height.roundToInt()))
                layout(limits.maxWidth, limits.maxHeight) { placed.place(place.left.roundToInt(), place.top.roundToInt()) }
            }
            .graphicsLayer {
                rotationZ = -TILT * shown.value * if (mirrored) -1 else 1
                alpha = (shown.value * 4).coerceIn(0f, 1f)
            }
            .shadow(14.dp, shape, clip = false)
            .clip(shape)
            .background(look.card.copy(alpha = 1f).let { if (look.light) Color.White.copy(alpha = 0.55f).compositeOver(it) else it })
            .border(0.5.dp, look.hairline, shape)
            .padding(horizontal = 11.dp),
        Arrangement.spacedBy(10.dp),
        Alignment.CenterVertically,
    ) {
        SiteIcon(site, 20.dp, 6.dp, look)
        Name(site.title, 15f, look.text, Modifier.weight(1f), true)
    }
}

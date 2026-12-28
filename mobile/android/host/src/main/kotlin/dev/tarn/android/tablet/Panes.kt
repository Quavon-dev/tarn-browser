// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

package dev.tarn.android.tablet

import android.view.MotionEvent
import android.view.PointerIcon.TYPE_HORIZONTAL_DOUBLE_ARROW
import android.view.PointerIcon.TYPE_VERTICAL_DOUBLE_ARROW
import androidx.compose.animation.core.animateRectAsState
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.focusable
import androidx.compose.foundation.gestures.detectDragGestures
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.hoverable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.requiredSize
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.CompositingStrategy
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.input.key.KeyEventType
import androidx.compose.ui.input.key.key
import androidx.compose.ui.input.key.onKeyEvent
import androidx.compose.ui.input.key.type
import androidx.compose.ui.input.pointer.PointerIcon
import androidx.compose.ui.input.pointer.pointerHoverIcon
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.LayoutCoordinates
import androidx.compose.ui.layout.boundsInRoot
import androidx.compose.ui.layout.layout
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.semantics.CustomAccessibilityAction
import androidx.compose.ui.semantics.ProgressBarRangeInfo
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.customActions
import androidx.compose.ui.semantics.progressBarRangeInfo
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.setProgress
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import dev.tarn.android.cards.Glyph
import dev.tarn.android.glass.Glass
import dev.tarn.android.glass.rounded
import dev.tarn.android.glass.solid
import dev.tarn.android.phone.Icon
import dev.tarn.android.phone.Icons
import dev.tarn.android.phone.Label
import dev.tarn.android.phone.Look
import dev.tarn.android.phone.SiteName
import dev.tarn.android.phone.TOUCH
import dev.tarn.android.phone.control
import dev.tarn.android.phone.presence
import dev.tarn.android.shell.Core
import dev.tarn.android.shell.EDGE
import dev.tarn.android.shell.PageStage
import dev.tarn.android.shell.pane
import kotlin.math.roundToInt
import kotlinx.coroutines.delay

private val TOP = 56.dp
private val GRIP = 24.dp
private const val LINGERS_MS = 300L
private const val TAPPED_MS = 4000L
private const val KEY_STEP = 0.05f

/** Lays this out over [place] of the root. */
internal fun Modifier.at(place: Rect) = layout { inner, limits ->
    val placed = inner.measure(Constraints.fixed(place.width.roundToInt().coerceAtLeast(0), place.height.roundToInt().coerceAtLeast(0)))
    layout(limits.maxWidth, limits.maxHeight) { placed.place(place.left.roundToInt(), place.top.roundToInt()) }
}

/** Shows [content] in the [front] pane of a split, or in the whole window without one. */
@Composable
internal fun InPane(front: Pane?, stage: PageStage, content: @Composable () -> Unit) {
    Box(if (front == null) Modifier.fillMaxSize() else Modifier.at(stage.page(front.place)).clipToBounds()) { content() }
}

private class Tap(val tab: String)

/** What lies on a split's pages: the frame around the one in front, the handles between them, and the address of the one whose top the pointer is at or was tapped. */
@Composable
internal fun Panes(stage: PageStage, core: Core, state: TabletState, split: Split, carry: Carry, hands: Hands, docked: Boolean) {
    val look = state.phone.look
    val density = LocalDensity.current
    val mirrored = LocalLayoutDirection.current == LayoutDirection.Rtl
    val room = stage.room
    val gap = with(density) { stage.frame.panes.dp.toPx() }
    val places = split.panes.map { it to pane(it.place, room, gap) }
    var over by remember { mutableStateOf<String?>(null) }
    var tapped by remember { mutableStateOf<Tap?>(null) }
    var shown by remember { mutableStateOf<String?>(null) }
    val hover = remember { MutableInteractionSource() }
    val held = hovered(hover)
    val now = rememberUpdatedState(places)
    DisposableEffect(stage) {
        val top = with(density) { TOP.toPx() }
        fun top(event: MotionEvent) = now.value.firstOrNull { (_, at) -> Offset(event.x, event.y) in at && event.y - at.top < top }?.first?.tab
        var down: String? = null
        val watch: (MotionEvent) -> Unit = { event ->
            when (event.actionMasked) {
                MotionEvent.ACTION_HOVER_ENTER, MotionEvent.ACTION_HOVER_MOVE -> over = top(event)
                MotionEvent.ACTION_HOVER_EXIT -> over = null
                MotionEvent.ACTION_DOWN -> down = top(event)
                MotionEvent.ACTION_UP -> down?.takeIf { it == top(event) }?.let { tapped = Tap(it) }
            }
        }
        stage.watchers += watch
        onDispose { stage.watchers -= watch }
    }
    LaunchedEffect(over, tapped, held) {
        if (over != null) shown = over
        if (over != null || held) return@LaunchedEffect
        tapped?.let { shown = it.tab }
        delay(if (tapped != null) TAPPED_MS else LINGERS_MS)
        tapped = null
        shown = null
    }
    for ((pane, at) in places) key(pane.tab) {
        val beneath = docked && if (mirrored) at.right >= room.right else at.left <= room.left
        val shape = around(stage.frame.corner.dp, beneath)
        pane.note?.let { note ->
            Box(Modifier.at(at).background(look.page, shape).control(look, stage.frame.corner.dp, null) { core.call("activate", "tab" to pane.tab) }, Alignment.Center) { Label(note, 15f, look.muted) }
        }
        if (pane.front) Box(Modifier.at(at).border(EDGE, look.accent, shape))
    }
    for (border in split.borders) key(border.column) { Handle(core, look, border, room) }
    for ((pane, at) in places) key("address", pane.tab) {
        val pill = presence(shown == pane.tab && pane.host.isNotEmpty() && carry.tab != pane.tab, look.still)
        if (pill.visible) Address(core, state, pane, at, carry, hands, Modifier.hoverable(hover).graphicsLayer {
            compositingStrategy = CompositingStrategy.ModulateAlpha
            alpha = pill.value.coerceIn(0f, 1f)
            if (!look.still) translationY = (pill.value - 1f) * 12.dp.toPx()
        })
    }
}

/** A pane's corners, square where it goes on [beneath] the sidebar. */
private fun around(corner: Dp, beneath: Boolean): Shape = if (beneath) RoundedCornerShape(topStart = 0.dp, bottomStart = 0.dp, topEnd = corner, bottomEnd = corner) else RoundedCornerShape(corner)

/** The address of a pane, on the opaque fill of security information. The shield of a page that is not secure opens its site card. */
@Composable
private fun Address(core: Core, state: TabletState, pane: Pane, at: Rect, carry: Carry, hands: Hands, modifier: Modifier) {
    val look = state.phone.look
    val glass = remember(look.addressSolid, look.light) { Glass.bar(look.addressSolid, look.light) }
    val ink = if (pane.warning != null) look.notSecure else look.addressText
    var place by remember { mutableStateOf(Rect.Zero) }
    Box(Modifier.at(at).padding(top = 9.dp, start = 12.dp, end = 12.dp), Alignment.TopCenter) {
        Row(
            modifier
                .widthIn(max = 420.dp)
                .onGloballyPositioned { place = it.boundsInRoot() }
                .spot(carry, "pane ${pane.tab}", Drop(pane.tab, "pane"))
                .carries(carry, hands.tab)
                .solid(glass, 22.dp)
                .control(look, 22.dp, pane.label) {
                    core.call("activate", "tab" to pane.tab)
                    hands.address(place)
                }
                .heightIn(min = 40.dp)
                .padding(horizontal = 15.dp, vertical = 4.dp),
            Arrangement.spacedBy(9.dp),
            Alignment.CenterVertically,
        ) {
            if (pane.warning == null) Glyph("shield", 17.dp, ink) else Box(Modifier.size(17.dp), Alignment.Center) {
                Box(Modifier.requiredSize(TOUCH).control(look, 24.dp, "${pane.warning}, ${pane.host}") {
                    if (!pane.front) core.call("activate", "tab" to pane.tab)
                    hands.show("site")
                }, Alignment.Center) { Icon(Icons.SHIELD_WARNING, 17.dp, ink) }
            }
            SiteName(pane.host, 15f, ink, Modifier.weight(1f, false).clearAndSetSemantics {})
        }
    }
}

/** The line between two panes, which a drag, the arrow keys or a screen reader moves; two taps make the panes even. */
@Composable
internal fun Handle(core: Core, look: Look, border: Border, room: Rect) {
    val share = if (border.column) border.line[0] else border.line[1]
    val hover = remember { MutableInteractionSource() }
    val focus = remember { MutableInteractionSource() }
    val place = remember { arrayOfNulls<LayoutCoordinates>(1) }
    var dragged by remember { mutableStateOf(false) }
    val now = rememberUpdatedState(room)
    val divider = if (border.column) "column" else "row"
    fun resize(to: Float) = core.call("split", "act" to "resize", "divider" to divider, "share" to to)
    fun even() = core.call("split", "act" to "even")
    val grip = with(LocalDensity.current) { GRIP.toPx() }
    val (x, y, w, h) = border.line
    val middle = Offset(room.left + (x + w / 2) * room.width, room.top + (y + h / 2) * room.height)
    val size = if (border.column) Size(grip, h * room.height) else Size(w * room.width, grip)
    val seen = presence(hovered(hover) || dragged || hovered(focus), look.still)
    Box(
        Modifier
            .at(Rect(middle - Offset(size.width / 2, size.height / 2), size))
            .onGloballyPositioned { place[0] = it }
            .pointerHoverIcon(PointerIcon(if (border.column) TYPE_HORIZONTAL_DOUBLE_ARROW else TYPE_VERTICAL_DOUBLE_ARROW))
            .hoverable(hover)
            .semantics {
                contentDescription = "Split Divider"
                progressBarRangeInfo = ProgressBarRangeInfo(share, 0f..1f)
                setProgress { resize(it); true }
                customActions = listOf(CustomAccessibilityAction("Make Panes Equal") { even(); true })
            }
            .onKeyEvent { event ->
                val by = when (event.key) {
                    Key.DirectionLeft, Key.DirectionUp -> -KEY_STEP
                    Key.DirectionRight, Key.DirectionDown -> KEY_STEP
                    else -> return@onKeyEvent false
                }
                if (event.type == KeyEventType.KeyDown) resize(share + by)
                true
            }
            .focusable(interactionSource = focus)
            .pointerInput(divider) { detectTapGestures(onDoubleTap = { even() }) }
            .pointerInput(divider) {
                detectDragGestures({ dragged = true }, { dragged = false }, { dragged = false }) { change, _ ->
                    change.consume()
                    val at = place[0]?.takeIf { it.isAttached }?.localToRoot(change.position) ?: return@detectDragGestures
                    now.value.run { resize(if (border.column) (at.x - left) / width else (at.y - top) / height) }
                }
            },
        Alignment.Center,
    ) {
        if (seen.visible) Box(
            Modifier.graphicsLayer { alpha = seen.value.coerceIn(0f, 1f) }
                .then(if (border.column) Modifier.size(5.dp, 56.dp) else Modifier.size(56.dp, 5.dp))
                .background(look.accent, CircleShape),
        )
    }
}

/** Where on the pages the tab in the hand would go. */
@Composable
internal fun Landing(carry: Carry, look: Look) {
    val shown = presence(carry.zone != null, look.still)
    var zone by remember { mutableStateOf(carry.zone) }
    carry.zone?.let { zone = it }
    val last = zone?.takeIf { shown.visible } ?: return
    val at by animateRectAsState(last.place, glide(look.still), label = "zone")
    val shape = rounded(14.dp)
    Box(
        Modifier.at(at).graphicsLayer { alpha = shown.value.coerceIn(0f, 1f) }.padding(4.dp).background(look.accent.copy(alpha = 0.18f), shape).border(2.5.dp, look.accent, shape).clearAndSetSemantics {},
        Alignment.Center,
    ) { Label(last.label, 15f, look.addressText, Modifier.background(look.address, CircleShape).padding(horizontal = 16.dp, vertical = 9.dp), FontWeight.Medium) }
}

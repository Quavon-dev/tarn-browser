// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

package dev.tarn.android.phone

import androidx.compose.animation.core.animate
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.Orientation
import androidx.compose.foundation.gestures.draggable
import androidx.compose.foundation.gestures.rememberDraggableState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.composed
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.input.nestedscroll.NestedScrollConnection
import androidx.compose.ui.input.nestedscroll.NestedScrollSource
import androidx.compose.ui.input.nestedscroll.nestedScroll
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.Velocity
import androidx.compose.ui.unit.dp
import androidx.compose.ui.zIndex
import dev.tarn.android.cards.Glyph
import dev.tarn.android.glass.rounded
import dev.tarn.android.shell.Core
import kotlin.math.abs
import kotlin.math.roundToInt
import kotlin.math.sign

private const val GIVES = 0.5f
private const val HOLDS = 0.15f
private const val LEAVES_MS = 140
internal const val TINTS = 24
private val FAR = 64.dp
private val FLICK = 1400.dp

/** The space beside the shown one, [by] places on. */
internal fun List<Space>.beside(by: Int): Space? = indexOfFirst { it.shown }.takeIf { it >= 0 }?.let { getOrNull(it + by) }

/** The pull that turns to the space beside: past the last or the first card, or anywhere across the tabs that lie in rows. */
internal class Turn : NestedScrollConnection {
    /** How far the tabs are pulled to the right, in pixels. */
    var by by mutableFloatStateOf(0f)
    var far = 1f
    var flick = 1f
    var width = 1f
    var still = false
    var mirrored = false
    var beside: (Int) -> Space? = { null }
    var go: (Space) -> Unit = {}
    private var arrives by mutableStateOf(false)

    /** The space whose colours the pull brings, and how many of [TINTS] steps of them; those of the shown one come with it. */
    val tint get() = if (still || arrives) null else next()?.let { it.ix to (abs(by) / width * TINTS).roundToInt().coerceAtMost(TINTS) }

    private fun on(pull: Float) = (if (pull < 0f) 1 else -1) * if (mirrored) -1 else 1

    /** The space the pull leads to. */
    fun next(pull: Float = by): Space? = if (pull == 0f) null else beside(on(pull))

    fun pull(more: Float) {
        by += more * if (next(by + more) == null) HOLDS else GIVES
    }

    suspend fun end(speed: Float) {
        val from = by
        val next = next()?.takeIf { abs(from) >= far || abs(speed) > flick && speed.sign == from.sign }
        if (next != null) {
            if (!still) animate(from, from.sign * width, animationSpec = tween(LEAVES_MS)) { at, _ -> by = at }
            arrives = true
            go(next)
            by = if (still) 0f else -from.sign * width
        }
        try {
            animate(by, 0f, animationSpec = motion(still)) { at, _ -> by = at }
        } finally {
            arrives = false
        }
    }

    override fun onPreScroll(available: Offset, source: NestedScrollSource): Offset {
        if (by == 0f || available.x.sign == by.sign || source != NestedScrollSource.UserInput) return Offset.Zero
        val before = by
        pull(available.x)
        if (by.sign != before.sign) by = 0f
        return Offset(available.x, 0f)
    }

    override fun onPostScroll(consumed: Offset, available: Offset, source: NestedScrollSource): Offset {
        if (available.x == 0f || source != NestedScrollSource.UserInput) return Offset.Zero
        pull(available.x)
        return Offset(available.x, 0f)
    }

    override suspend fun onPreFling(available: Velocity): Velocity {
        if (by == 0f) return Velocity.Zero
        end(available.x)
        return available
    }
}

@Composable
internal fun rememberTurn(core: Core, spaces: List<Space>, look: Look): Turn {
    val turn = remember { Turn() }
    val density = LocalDensity.current
    val mirrored = LocalLayoutDirection.current == LayoutDirection.Rtl
    SideEffect {
        turn.far = with(density) { FAR.toPx() }
        turn.flick = with(density) { FLICK.toPx() }
        turn.still = look.still
        turn.mirrored = mirrored
        turn.beside = spaces::beside
        turn.go = { core.call("space", "ix" to it.ix) }
    }
    LaunchedEffect(turn) {
        var tinted = false
        fun tint(of: Pair<Int, Int>?) {
            if (of != null || tinted) core.call("spacePull", "ix" to of?.first, "share" to (of?.second ?: 0) / TINTS.toFloat())
            tinted = of != null
        }
        try {
            snapshotFlow { turn.tint }.collect(::tint)
        } finally {
            tint(null)
        }
    }
    return turn
}

/** Feeds [turn] from what scrolls within, or with [across] from a pull anywhere on it. */
internal fun Modifier.turns(turn: Turn, across: Boolean) = composed {
    onSizeChanged { turn.width = it.width.toFloat() }.nestedScroll(turn)
        .then(if (across) Modifier.draggable(rememberDraggableState(turn::pull), Orientation.Horizontal, onDragStopped = { turn.end(it) }) else Modifier)
}

/** Keeps what follows [turn] within these bounds while it is pulled. */
internal fun Modifier.holds(turn: Turn) = graphicsLayer { clip = turn.by != 0f }

/** Follows the pull of [turn]. */
internal fun Modifier.turned(turn: Turn) = graphicsLayer { if (!turn.still) translationX = turn.by }

/** The name of the space a pull leads to, in the room it opens. */
@Composable
internal fun BoxScope.Leads(turn: Turn, look: Look) {
    val pulled by remember(turn) { derivedStateOf { turn.next() } }
    val there by remember(turn) { derivedStateOf { turn.next() != null && abs(turn.by) >= turn.far && abs(turn.by) < turn.width / 2 } }
    val right by remember(turn) { derivedStateOf { turn.by < 0f } }
    var shown by remember { mutableStateOf<Space?>(null) }
    val haptics = LocalHapticFeedback.current
    LaunchedEffect(there) { if (there) haptics.performHapticFeedback(HapticFeedbackType.GestureThresholdActivate) }
    pulled?.let { shown = it }
    val space = shown ?: return
    if (pulled == null) return
    val edge = if (right == (LocalLayoutDirection.current == LayoutDirection.Ltr)) Alignment.CenterEnd else Alignment.CenterStart
    Row(
        Modifier
            .align(edge)
            .zIndex(if (look.still) 1f else 0f)
            .padding(horizontal = 12.dp)
            .graphicsLayer {
                alpha = part(abs(turn.by), turn.far * 0.25f, turn.far)
                val scale = if (there && !look.still) 1f else 0.94f
                scaleX = scale
                scaleY = scale
            }
            .background(if (look.still) look.card.copy(alpha = 1f) else Color.Transparent, rounded(19.dp))
            .background(if (there) look.accent.copy(alpha = 0.24f) else look.field, rounded(19.dp))
            .edged(look, 19.dp)
            .heightIn(min = 38.dp)
            .widthIn(max = 136.dp)
            .padding(horizontal = 14.dp, vertical = 6.dp)
            .clearAndSetSemantics {},
        Arrangement.spacedBy(8.dp),
        Alignment.CenterVertically,
    ) {
        if (space.glyph != null) Glyph(space.glyph, 15.dp, look.text) else Box(Modifier.size(8.dp).background(space.tint ?: look.accent, rounded(4.dp)))
        Label(space.name, 15f, look.text, weight = FontWeight.SemiBold)
    }
}

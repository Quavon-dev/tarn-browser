// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

package dev.tarn.android.phone

import androidx.compose.animation.core.animate
import androidx.compose.animation.core.tween
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.awaitTouchSlopOrCancellation
import androidx.compose.foundation.gestures.drag
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.composed
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.toPixelMap
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.input.pointer.positionChange
import androidx.compose.ui.input.pointer.util.VelocityTracker
import androidx.compose.ui.input.pointer.util.addPointerInputChange
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import dev.tarn.android.shell.Core
import dev.tarn.android.shell.PageStage
import kotlin.math.abs
import kotlin.math.roundToInt
import kotlin.math.sign
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.launch

private const val HOLDS = 0.25f
private const val LIFTS = 0.5f
private const val COMES_FROM = 0.6f
private const val LEAVES_MS = 170
private const val FADES_MS = 160
private val HIGHEST = 72.dp
private val LOWEST = 8.dp

/** The tabs before and after the open one. */
internal data class Beside(val previous: String? = null, val next: String? = null)

/** What follows a finger that swipes the bar: the page on its way to the tab beside it, the address and the bar. */
internal class Slide(private val scope: CoroutineScope) {
    /** How far the page is to the right of its place, in pixels. */
    var by by mutableFloatStateOf(0f)
        private set

    /** How far the address alone is. */
    var nudge by mutableFloatStateOf(0f)
        private set

    /** How far the bar is above its place, negative as it rises. */
    var lift by mutableFloatStateOf(0f)
        private set

    /** The tab whose picture covers its page until that has drawn, and how much of it is left. */
    var held by mutableStateOf<String?>(null)
        private set
    var veil by mutableFloatStateOf(0f)
        private set
    var beside by mutableStateOf(Beside())
        private set
    var width = 1f

    /** Takes a picture of the page a swipe leaves. */
    var leaves: () -> Unit = {}
    private var goes: (suspend () -> Unit)? = null
    private var moving: Job? = null
    private var fading: Job? = null

    private fun move(motion: suspend () -> Unit) {
        moving?.cancel()
        moving = scope.launch { motion() }
    }

    /** A finger is on the bar: what moves stops under it. */
    fun grab() = moving?.cancel()

    /** It left without a swipe: what it stopped goes on. */
    fun resume(still: Boolean) = goes?.let(::move) ?: rest(still)

    fun begin(beside: Beside) {
        goes = null
        fading?.cancel()
        held = null
        this.beside = beside
    }

    fun turn(to: Float, right: Boolean) {
        by = to * if (right) 1f else HOLDS
    }

    fun push(to: Float, leads: Boolean) {
        nudge = to * if (leads) 1f else HOLDS
    }

    fun raise(to: Float, highest: Float, lowest: Float) {
        lift = (to * LIFTS).coerceIn(-highest, lowest)
    }

    fun rest(still: Boolean) = move { settle(still) }

    private suspend fun settle(still: Boolean) {
        val (page, address, bar) = Triple(by, nudge, lift)
        animate(1f, 0f, animationSpec = motion(still)) { left, _ ->
            by = page * left
            nudge = address * left
            lift = bar * left
        }
    }

    /** Slides the page away to [side] and the tab [to] in, which [open] opens once it is there. */
    fun go(to: String, side: Float, still: Boolean, open: () -> Unit) {
        if (still) {
            open()
            rest(true)
            return
        }
        val motion: suspend () -> Unit = {
            animate(by, side * width, animationSpec = tween(LEAVES_MS)) { at, _ -> by = at }
            goes = null
            held = to
            veil = 1f
            open()
            by = 0f
            nudge = -side * width * COMES_FROM
            fading = scope.launch {
                animate(1f, 0f, animationSpec = tween(FADES_MS, FADES_MS / 2)) { left, _ -> veil = left }
                held = null
            }
            settle(false)
        }
        goes = motion
        move(motion)
    }
}

/** [act], with [undo] when the gesture ends before the finger does, as when what it is on goes. */
internal inline fun <T> cutShort(undo: () -> Unit, act: () -> T): T = try {
    act()
} catch (e: CancellationException) {
    undo()
    throw e
}

/** Feeds [slide] from a finger that swipes over the bar and asks the core what its end does; [alone]: on the address alone, not on the bar around it. */
internal fun Modifier.swiped(core: Core, slide: Slide, state: PhoneState, alone: Boolean): Modifier = if (!state.swipes) this else composed {
    val latest = rememberUpdatedState(state)
    val way = if (LocalLayoutDirection.current == LayoutDirection.Rtl) -1f else 1f
    pointerInput(core, slide, alone, way) {
        awaitEachGesture {
            val down = awaitFirstDown(requireUnconsumed = false)
            slide.grab()
            val address = alone || latest.value.run { !plus && this.address != null } && down.position.x in TOUCH.toPx()..size.width - TOUCH.toPx()
            val tracker = VelocityTracker().apply { addPointerInputChange(down) }
            var moved = Offset.Zero
            val first = cutShort({ slide.resume(latest.value.look.still) }) {
                awaitTouchSlopOrCancellation(down.id) { change, over ->
                    change.consume()
                    tracker.addPointerInputChange(change)
                    moved = over
                }
            }
            val now = latest.value
            val still = now.look.still
            if (first == null) {
                slide.resume(still)
                return@awaitEachGesture
            }
            val (sideways, from) = (abs(moved.x) > abs(moved.y)) to slide.by
            slide.begin(now.beside)
            if (!address) slide.leaves()
            fun follow() {
                val x = from + moved.x
                when {
                    still -> Unit
                    !sideways -> slide.raise(moved.y, HIGHEST.toPx(), LOWEST.toPx())
                    now.folded -> Unit
                    address -> slide.push(moved.x, if (moved.x * way > 0) now.back else now.forward)
                    else -> slide.turn(x, (if (x * way > 0) now.beside.previous else now.beside.next) != null)
                }
            }
            follow()
            val lifted = cutShort({ slide.rest(still) }) {
                drag(first.id) { change ->
                    moved += change.positionChange()
                    tracker.addPointerInputChange(change)
                    change.consume()
                    follow()
                }
            }
            if (!lifted) {
                slide.rest(still)
                return@awaitEachGesture
            }
            val speed = tracker.calculateVelocity()
            val x = moved.x + if (address) 0f else from
            val to = core.call(
                "swipe",
                "address" to address,
                "x" to x * way / density,
                "y" to moved.y / density,
                "vx" to speed.x * way / density,
                "vy" to speed.y / density,
                "width" to slide.width / density,
            )
            if (to is String) slide.go(to, x.sign, still) { core.call("activate", "tab" to to) } else slide.rest(still)
        }
    }
}

/** Lets the page follow [slide]. */
@Composable
internal fun Follows(stage: PageStage, slide: Slide) {
    LaunchedEffect(stage, slide) {
        snapshotFlow { slide.by }.collect {
            stage.pages.translationX = it
            stage.invalidate()
        }
    }
    DisposableEffect(stage) { onDispose { stage.pages.translationX = 0f } }
}

/** The pages beside the open one, as they last looked, in the room it leaves. */
@Composable
internal fun Neighbours(stage: PageStage, slide: Slide, tabs: List<Tab>, look: Look) {
    val shown by remember(slide) { derivedStateOf { slide.by != 0f } }
    val way = if (LocalLayoutDirection.current == LayoutDirection.Rtl) -1f else 1f
    val held = slide.held
    if (held != null) Neighbour(stage, tabs.firstOrNull { it.id == held }, look, Modifier.graphicsLayer { alpha = slide.veil })
    else if (shown) for ((id, side) in listOf(slide.beside.previous to -way, slide.beside.next to way)) {
        if (id != null) Neighbour(stage, tabs.firstOrNull { it.id == id }, look, Modifier.graphicsLayer { translationX = slide.by + side * size.width })
    }
}

@Composable
private fun Neighbour(stage: PageStage, tab: Tab?, look: Look, modifier: Modifier) {
    val still = LocalPictures.current.named(tab?.still)
    val ground = remember(still, look) { still?.toPixelMap(0, 0, 1, 1)?.get(0, 0) ?: look.page.copy(alpha = 1f) }
    val room = stage.room
    Box(modifier.fillMaxSize().background(ground).clearAndSetSemantics {}, Alignment.Center) {
        if (still != null) Image(
            still,
            null,
            Modifier.align(Alignment.TopStart).offset { IntOffset(0, room.top.roundToInt()) }.fillMaxWidth().height(with(LocalDensity.current) { room.height.toDp() }),
            Alignment.TopCenter,
            ContentScale.FillWidth,
        ) else if (tab != null) Column(Modifier.padding(horizontal = 32.dp), Arrangement.spacedBy(14.dp), Alignment.CenterHorizontally) {
            SiteIcon(tab.site, 56.dp, 14.dp, look)
            Label(tab.title, 16f, look.text, weight = FontWeight.Medium, align = TextAlign.Center, lines = 2)
        }
    }
}

// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

package dev.tarn.android.phone

import android.graphics.Picture
import android.os.Build
import android.os.SystemClock
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.displayCutout
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.systemBars
import androidx.compose.foundation.layout.union
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.runtime.FloatState
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.State
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.BlurredEdgeTreatment
import androidx.compose.ui.draw.blur
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.drawscope.drawIntoCanvas
import androidx.compose.ui.graphics.drawscope.scale
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.nativeCanvas
import androidx.compose.ui.graphics.toArgb
import androidx.compose.ui.input.pointer.PointerEventPass
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.layout
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import dev.tarn.android.glass.rounded
import dev.tarn.android.shell.Core
import javax.xml.parsers.DocumentBuilderFactory
import kotlin.math.roundToInt
import kotlinx.coroutines.delay

private const val LINKS_AT = 606f / 874f
private val LINKS_WIDE = 480.dp
private val LINK_ICON = 58.dp
private const val TAP_MS = 500L

/** What a new tab shows behind the bar: the backdrop and the quick links. */
@Composable
internal fun StartPage(core: Core, state: PhoneState, start: Start, below: Dp, hold: (Site, Rect) -> Unit) {
    val look = state.look
    val safe = WindowInsets.systemBars.union(WindowInsets.displayCutout)
    val names = remember { mutableFloatStateOf(0f) }
    Ground(look)
    if (state.scene.lake) Lake(core, look, names) else Backdrop(core, look, state.scene)
    Column(
        Modifier
            .fillMaxSize()
            .windowInsetsPadding(safe)
            .verticalScroll(rememberScrollState())
            .layout { inner, limits ->
                val placed = inner.measure(limits.copy(minHeight = 0, minWidth = 0))
                val height = maxOf(limits.minHeight, placed.height + below.roundToPx())
                val top = minOf(limits.minHeight * LINKS_AT, (height - below.roundToPx() - placed.height).toFloat()).coerceAtLeast(0f)
                names.floatValue = safe.getTop(this) + top + LINK_ICON.toPx()
                layout(limits.maxWidth, height) { placed.place((limits.maxWidth - placed.width) / 2, top.roundToInt()) }
            }
            .widthIn(max = LINKS_WIDE)
            .padding(horizontal = 24.dp),
        Arrangement.spacedBy(18.dp),
        Alignment.CenterHorizontally,
    ) {
        start.mark?.let { mark ->
            Row(
                Modifier.background(look.address, rounded(18.dp)).padding(horizontal = 14.dp, vertical = 9.dp),
                Arrangement.spacedBy(8.dp),
                Alignment.CenterVertically,
            ) {
                Icon(Icons.named(mark.glyph), 16.dp, look.addressText)
                Label(mark.note, 13f, look.addressText, weight = FontWeight.Medium, lines = 3, family = null)
            }
        }
        Links(core, start.tiles, look, start.ink, LINK_ICON, 15.dp, 7.dp, true, hold)
        start.servers?.let { LocalServers(core, it, look) }
        state.day?.let { Agenda(core, it, look, Modifier.background(look.card, rounded(20.dp)).edged(look, 20.dp).padding(horizontal = 4.dp, vertical = 2.dp)) }
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
internal fun LocalServers(core: Core, servers: Servers, look: Look) = Column(
    Modifier.background(look.card, rounded(20.dp)).edged(look, 20.dp).padding(horizontal = 14.dp, vertical = 10.dp),
    Arrangement.spacedBy(4.dp),
    Alignment.CenterHorizontally,
) {
    Label(servers.title, 13f, look.muted, lines = 2)
    FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp, Alignment.CenterHorizontally)) {
        for (act in servers.acts) Box(Modifier.control(look, 24.dp, null) { act.call?.let(core::call) }.padding(vertical = 5.dp)) {
            Label(act.label, 14.5f, look.text, Modifier.background(look.tile, rounded(19.dp)).padding(horizontal = 14.dp, vertical = 9.dp), FontWeight.Medium)
        }
    }
}

/** What lies behind the overview: the backdrop at rest and out of focus, or the plain page where nothing is see-through. */
@Composable
internal fun Veil(core: Core, look: Look, scene: Scene, presence: State<Float>) {
    Box(Modifier.fillMaxSize().graphicsLayer { alpha = presence.value.coerceIn(0f, 1f) }.background(look.page.copy(alpha = 1f))) {
        if (look.bar.alpha == 1f && (!scene.lake || Build.VERSION.SDK_INT < 31)) return@Box
        Box(Modifier.fillMaxSize().blur(VEIL_BLUR, BlurredEdgeTreatment.Rectangle)) {
            Ground(look)
            if (scene.lake) Lake(core, look, remember { mutableFloatStateOf(0f) }) else Backdrop(core, look, scene.copy(moves = false, touches = false))
        }
        Box(Modifier.fillMaxSize().background(look.page.copy(alpha = if (look.light) 0.63f else 0.69f)))
    }
}

private val VEIL_BLUR = 41.dp

/** The theme's gradient and wash, which lie beneath the backdrop. */
@Composable
internal fun Ground(look: Look) = Canvas(Modifier.fillMaxSize()) {
    fun lay(colors: List<Color>, slope: Float) {
        val (x, y, toX, toY) = ends(slope, size.width, size.height)
        drawRect(Brush.linearGradient(colors, center + Offset(x, y), center + Offset(toX, toY)))
    }
    lay(look.window, look.slope)
    look.wash?.let { lay(it.colors, it.slope) }
}

@Composable
internal fun Lake(core: Core, look: Look, names: FloatState) {
    val density = LocalDensity.current.density
    var drawn by remember { mutableStateOf<Pair<Any, Picture?>?>(null) }
    Canvas(Modifier.fillMaxSize()) {
        val asked = listOf(size, look, names.floatValue)
        val (width, height) = size.width / density to size.height / density
        val picture = drawn?.takeIf { it.first == asked } ?: (asked to picture(core, width, height, names.floatValue / density)).also { drawn = it }
        picture.second?.let { lake -> scale(density, pivot = Offset.Zero) { drawIntoCanvas { it.nativeCanvas.drawPicture(lake) } } }
    }
}

private fun picture(core: Core, width: Float, height: Float, names: Float): Picture? {
    val svg = core.call(command("lake", "width" to width, "height" to height, "names" to names)) as? String ?: return null
    return lake(DocumentBuilderFactory.newInstance().newDocumentBuilder().parse(svg.byteInputStream()).documentElement)
}

/** The seconds a drawing has run for, told [every] so many milliseconds while it [moves]. */
@Composable
internal fun clock(moves: Boolean, every: Long): FloatState {
    val time = remember { mutableFloatStateOf(0f) }
    LaunchedEffect(moves, every) {
        var before = 0L
        while (moves) {
            withFrameNanos { now ->
                if (before != 0L) time.floatValue += minOf(now - before, 250_000_000L) / 1e9f
                before = now
            }
            delay(every)
        }
    }
    return time
}

private class Tap(val at: Offset, val since: Long)

@Composable
internal fun Backdrop(core: Core, look: Look, scene: Scene) {
    val moves = scene.moves && !look.still
    val time by clock(moves, scene.every)
    var finger by remember { mutableStateOf<Offset?>(null) }
    var tap by remember { mutableStateOf<Tap?>(null) }
    val painter = remember { Painter() }
    val watched = if (!scene.touches || look.still) Modifier else Modifier.pointerInput(Unit) {
        awaitEachGesture {
            val down = awaitFirstDown(false, PointerEventPass.Initial)
            var steady = true
            while (true) {
                val event = awaitPointerEvent(PointerEventPass.Initial)
                val change = event.changes.firstOrNull { it.id == down.id }
                if (event.changes.size > 1 || change == null || (change.position - down.position).getDistance() > viewConfiguration.touchSlop) steady = false
                finger = event.changes.firstOrNull { it.pressed }?.position
                if (finger != null) continue
                if (steady && change != null && change.uptimeMillis - down.uptimeMillis <= TAP_MS) tap = Tap(down.position, SystemClock.uptimeMillis())
                return@awaitEachGesture
            }
        }
    }
    Canvas(Modifier.fillMaxSize().then(watched)) {
        val frame = core.frame(size.width / density, size.height / density, time, pointer(finger, tap), !moves)
        scale(density, pivot = Offset.Zero) {
            drawIntoCanvas {
                val canvas = it.nativeCanvas
                val whole = scene.strength >= 1f
                if (!whole) canvas.saveLayerAlpha(null, (scene.strength * 255).toInt())
                painter.draw(canvas, frame, scene.ground.toArgb())
                if (!whole) canvas.restore()
            }
        }
    }
}

private fun Density.pointer(finger: Offset?, tap: Tap?): FloatArray? {
    val at = finger?.div(density)
    if (tap == null) return at?.let { floatArrayOf(it.x, it.y) }
    return floatArrayOf(at?.x ?: Float.NaN, at?.y ?: Float.NaN, tap.at.x / density, tap.at.y / density, (SystemClock.uptimeMillis() - tap.since) / 1000f)
}

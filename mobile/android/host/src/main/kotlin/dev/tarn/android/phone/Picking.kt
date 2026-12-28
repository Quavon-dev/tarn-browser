// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

package dev.tarn.android.phone

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.ClipOp
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.drawscope.clipRect
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.pointer.changedToUp
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.paneTitle
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.drawText
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.rememberTextMeasurer
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.tarn.android.glass.Glass
import dev.tarn.android.glass.glass
import dev.tarn.android.glass.rounded
import dev.tarn.android.shell.AREA
import dev.tarn.android.shell.Core
import dev.tarn.android.shell.MEASURE
import dev.tarn.android.shell.PAGE
import dev.tarn.android.shell.PageStage
import dev.tarn.android.shell.TRAIL
import kotlin.math.max
import kotlin.math.min
import org.json.JSONObject

/** What is done on the page itself: picking an element, choosing an area, measuring and going along the tab's history. */
internal class Using(val picking: Presence, val area: Presence, val ruler: Presence, val trail: Presence) {
    val visible get() = picking.visible || area.visible || ruler.visible || trail.visible
    val value get() = maxOf(maxOf(picking.value, area.value), maxOf(ruler.value, trail.value))
}

@Composable
internal fun using(state: PhoneState, screen: String) =
    Using(presence(state.picking != null, state.look.still), presence(screen == AREA, state.look.still), presence(screen == MEASURE, state.look.still), presence(screen == TRAIL, state.look.still))

/** Those tools over the page, their hints [below] up from the lower edge; the history grows out of the button at [from]. */
@Composable
internal fun Tools(core: Core, stage: PageStage, state: PhoneState, using: Using, below: Dp, from: Rect, show: (String) -> Unit, near: Boolean = false) {
    val look = state.look
    val dp = LocalDensity.current.density
    fun marked(name: String, chosen: Rect): Any? {
        val page = stage.placed()
        val at = if (chosen.isEmpty) chosen else chosen.translate(-page.topLeft)
        return core.call(name, "width" to page.width / dp, "height" to page.height / dp, "x" to at.left / dp, "y" to at.top / dp, "wide" to at.width / dp, "high" to at.height / dp)
    }
    if (using.ruler.visible) Shown(core, MEASURE) { shown ->
        Ruler(look, shown.getString("title"), stage::placed, using.ruler, { show(PAGE) }) { marked("measure", it) as? JSONObject }
        Box(Modifier.fillMaxSize()) { Hint(stage, look, shown.getString("hint"), shown.getString("leave"), below, using.ruler) { show(PAGE) } }
    }
    if (using.area.visible) Shown(core, AREA) { shown ->
        Area(shown.getString("title"), stage::placed, using.area, { show(PAGE) }) { marked("captureArea", it) }
        Box(Modifier.fillMaxSize()) { Hint(stage, look, shown.getString("hint"), shown.getString("leave"), below, using.area) { show(PAGE) } }
    }
    if (using.picking.visible) {
        var shown by remember { mutableStateOf(state.picking) }
        state.picking?.let { shown = it }
        shown?.let { Box(Modifier.fillMaxSize()) { Hint(stage, look, it.text, it.stop, below, using.picking) { core.call(it.stops) } } }
    }
    if (using.trail.visible) Shown(core, TRAIL) { Trail(core, stage, look, it, using.trail, from, near) { show(PAGE) } }
}

/** What to do on the page, and the way to leave it, in the place of the bar. */
@Composable
internal fun BoxScope.Hint(stage: PageStage, look: Look, text: String, stop: String, below: Dp, presence: Presence, leave: () -> Unit) {
    val glass = remember(look.card, look.light) { Glass.card(look.card, look.light) }
    Row(
        Modifier
            .align(Alignment.BottomCenter)
            .graphicsLayer {
                alpha = presence.value.coerceIn(0f, 1f)
                if (!look.still) translationY = (1f - presence.value) * 40.dp.toPx()
            }
            .padding(horizontal = 16.dp)
            .padding(bottom = below)
            .widthIn(max = 480.dp)
            .glass(stage, glass, 28.dp)
            .padding(start = 20.dp, end = 5.dp, top = 5.dp, bottom = 5.dp),
        Arrangement.spacedBy(14.dp),
        Alignment.CenterVertically,
    ) {
        Label(text, 15.5f, look.text, Modifier.weight(1f, fill = false).semantics { liveRegion = LiveRegionMode.Polite }, FontWeight.Medium, lines = 3)
        Box(Modifier.heightIn(min = TOUCH).background(look.field, rounded(24.dp)).control(look, 24.dp, null, press = leave).padding(horizontal = 18.dp), Alignment.Center) { Label(stop, 15.5f, look.text, weight = FontWeight.SemiBold) }
    }
}

/** The rectangle between two corners, within [page]. */
internal fun spanned(from: Offset, to: Offset, page: Rect) =
    Rect(min(from.x, to.x), min(from.y, to.y), max(from.x, to.x), max(from.y, to.y)).intersect(page).let { if (it.width < 0f || it.height < 0f) Rect.Zero else it }

/** Tells [moved] what a finger spans of the [page], and null once it is cut short; [done] gets what it spanned when it was lifted. */
private fun Modifier.spanning(moved: (Rect?) -> Unit, page: () -> Rect, done: (Rect) -> Unit) = pointerInput(Unit) {
    awaitEachGesture {
        val down = awaitFirstDown()
        var chosen = Rect.Zero
        var lifted = false
        try {
            while (true) {
                val change = awaitPointerEvent().changes.firstOrNull { it.id == down.id } ?: break
                chosen = spanned(down.position, change.position, page())
                moved(chosen)
                lifted = change.changedToUp()
                change.consume()
                if (!change.pressed) break
            }
        } finally {
            if (lifted) done(chosen) else moved(null)
        }
    }
}

/** Darkens the page at [page] of the screen, all but what a finger drags over, which [take] gets. */
@Composable
internal fun Area(title: String, page: () -> Rect, presence: Presence, close: () -> Unit, take: (Rect) -> Unit) {
    var chosen by remember { mutableStateOf<Rect?>(null) }
    Closes(close)
    Canvas(
        Modifier
            .fillMaxSize()
            .semantics { paneTitle = title }
            .graphicsLayer { alpha = presence.value.coerceIn(0f, 1f) }
            .spanning({ chosen = it }, page) {
                take(it)
                chosen = null
            },
    ) {
        val all = page()
        val hole = chosen ?: Rect.Zero
        clipRect(hole.left, hole.top, hole.right, hole.bottom, ClipOp.Difference) { drawRect(Color.Black.copy(alpha = 0.42f), all.topLeft, all.size) }
        if (chosen == null) return@Canvas
        val edge = 1.5.dp.toPx()
        drawRect(Color.Black.copy(alpha = 0.55f), hole.topLeft - Offset(edge, edge), Size(hole.width + 2 * edge, hole.height + 2 * edge), style = Stroke(edge))
        drawRect(Color.White, hole.topLeft, hole.size, style = Stroke(edge))
    }
}

/** Rulers along the page at [page] of the screen and the size of what a finger drags over; [measure] answers with both. */
@Composable
private fun Ruler(look: Look, title: String, page: () -> Rect, presence: Presence, close: () -> Unit, measure: (Rect) -> JSONObject?) {
    var box by remember { mutableStateOf<Rect?>(null) }
    Closes(close)
    val writer = rememberTextMeasurer()
    val place = page()
    val shown = remember(box, place) { measure(box ?: Rect.Zero) } ?: return
    val small = with(LocalDensity.current) { 9.dp.toSp() }
    Canvas(
        Modifier.fillMaxSize().semantics { paneTitle = title }.graphicsLayer { alpha = presence.value.coerceIn(0f, 1f) }.spanning({ box = it }, page) {
            if (measure(it)?.optBoolean("click") == true) close()
        },
    ) {
        val thick = shown.getDouble("ruler").dp.toPx()
        for ((name, across) in listOf("across" to true, "down" to false)) {
            drawRect(look.page.copy(alpha = 1f), place.topLeft, if (across) Size(place.width, thick) else Size(thick, place.height))
            for (tick in shown.getJSONArray(name).objects()) {
                val at = tick.getDouble("at").dp.toPx()
                val label = tick.words("label")
                val long = if (label == null) thick / 4 else thick / 2
                val wide = 1.dp.toPx()
                drawRect(look.muted, place.topLeft + if (across) Offset(at, thick - long) else Offset(thick - long, at), if (across) Size(wide, long) else Size(long, wide))
                if (label == null || at == 0f) continue
                val text = writer.measure(label, TextStyle(look.text, small))
                val gap = 2.dp.toPx()
                val to = place.topLeft + if (across) Offset(at + gap, gap) else Offset(gap, at + gap)
                if (to.x + text.size.width <= place.right && to.y + text.size.height <= place.bottom) drawText(text, topLeft = to)
            }
        }
        val drawn = box ?: return@Canvas
        drawRect(look.accent, drawn.topLeft, drawn.size, style = Stroke(2.dp.toPx()))
        val label = writer.measure(shown.getString("label"), TextStyle(look.page.copy(alpha = 1f), 13.sp, FontWeight.Medium))
        val (aside, above) = 6.dp.toPx() to 3.dp.toPx()
        val tag = Size(label.size.width + 2 * aside, label.size.height + 2 * above)
        val at = Offset(min(drawn.left, place.right - tag.width), min(drawn.bottom + 4.dp.toPx(), place.bottom - tag.height))
        drawRoundRect(look.accent, at, tag, CornerRadius(6.dp.toPx()))
        drawText(label, topLeft = at + Offset(aside, above))
    }
}

// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

package dev.tarn.android.screens

import androidx.compose.foundation.Image
import androidx.compose.foundation.ScrollState
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.gestures.animateScrollBy
import androidx.compose.foundation.gestures.detectDragGestures
import androidx.compose.foundation.gestures.scrollBy
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.absoluteOffset
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.semantics.CustomAccessibilityAction
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.customActions
import androidx.compose.ui.semantics.isTraversalGroup
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import dev.tarn.android.glass.rounded
import dev.tarn.android.phone.LocalPictures
import dev.tarn.android.settings.Heading
import dev.tarn.android.settings.LocalLook
import dev.tarn.android.settings.Push
import dev.tarn.android.settings.Small
import dev.tarn.android.settings.TOUCH
import dev.tarn.android.settings.Words
import dev.tarn.android.settings.beneath
import dev.tarn.android.settings.objects
import dev.tarn.android.settings.words
import dev.tarn.android.shell.Core
import kotlinx.coroutines.launch
import org.json.JSONObject

private val CARD = rounded(12.dp)
private val LEAST = 280.dp

/** How far beyond its things the board goes on, to put one there. */
private const val FREE = 240f
private const val EDGE = 24f

/** The easels of the profile: the one shown with its notes and page clips where they were put, and the others to choose from. */
@Composable
internal fun Easels(core: Core, panel: JSONObject, open: (String) -> Unit, close: () -> Unit) {
    val doing = remember(core) { Doing(core, open) }
    val title = panel.getString("title")
    val easel = panel.optJSONObject("easel")
    Ground(core, title, doing, Dp.Unspecified) {
        val look = LocalLook.current
        val density = LocalDensity.current
        BoxWithConstraints {
            val all = maxHeight
            val wide = maxWidth >= READABLE
            val done = remember { FocusRequester() }
            LaunchedEffect(Unit) { done.requestFocus() }
            var head by remember { mutableStateOf(0.dp) }
            Column(Modifier.fillMaxSize().verticalScroll(rememberScrollState()).padding(horizontal = 16.dp)) {
                Column(Modifier.onSizeChanged { head = with(density) { it.height.toDp() } }.padding(bottom = 12.dp), Arrangement.spacedBy(10.dp)) {
                    Row(Modifier.fillMaxWidth().padding(top = 6.dp), Arrangement.spacedBy(8.dp), Alignment.CenterVertically) {
                        Heading(title, 28f, Modifier.weight(1f))
                        if (wide) Acts(panel, doing)
                        val more = easel?.objects("acts").orEmpty()
                        if (more.isNotEmpty()) Small("ellipsis", easel?.getString("more").orEmpty()) { doing.menu = JSONObject().put("title", easel?.getString("title")).put("acts", easel?.getJSONArray("acts")) }
                        Push("Done", Modifier.focusRequester(done), press = close)
                    }
                    Words(panel.getString("note"), 13.5f, look.muted)
                    if (!wide) Row(Modifier.horizontalScroll(rememberScrollState()), Arrangement.spacedBy(8.dp)) { Acts(panel, doing) }
                    Choices(panel, easel, doing)
                    panel.words("empty")?.let { Words(it, 15f, look.muted, Modifier.semantics { liveRegion = LiveRegionMode.Polite }) }
                }
                if (easel != null) key(easel.getString("title")) { Canvas(easel, doing, Modifier.height(maxOf(LEAST, all - head - 14.dp - beneath()))) }
                Spacer(Modifier.height(14.dp + beneath()))
            }
        }
    }
}

@Composable
private fun Acts(panel: JSONObject, doing: Doing) {
    for (act in panel.objects("acts")) Push(act.getString("label")) { doing.run(act) }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun Choices(panel: JSONObject, easel: JSONObject?, doing: Doing) {
    val easels = panel.objects("easels")
    if (easels.isNotEmpty()) FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        for (one in easels) {
            val on = one.getBoolean("on")
            Push(one.getString("label"), Modifier.semantics { selected = on }, main = on) { doing.send(one.getJSONObject("call")) }
        }
    } else if (easel != null) Heading(easel.getString("title"), 18f)
}

/**
 * Where things lie is the same in every language, so the canvas always runs from left to right. It
 * opens at the first of them, and a button at each edge leads to those that lie beyond it.
 */
@Composable
private fun Canvas(easel: JSONObject, doing: Doing, modifier: Modifier) = CompositionLocalProvider(LocalLayoutDirection provides LayoutDirection.Ltr) {
    val look = LocalLook.current
    val density = LocalDensity.current.density
    val size = easel.getJSONArray("canvas")
    val (width, height) = size.getDouble(0).toFloat() to size.getDouble(1).toFloat()
    val items = easel.objects("items")
    val frames = items.map { item -> item.getJSONArray("frame").let { frame -> List(4) { frame.getDouble(it).toFloat() } } }
    fun first(side: Int) = frames.minOfOrNull { it[side] } ?: 0f
    fun last(side: Int) = frames.maxOfOrNull { it[side] + it[side + 2] } ?: 0f
    val across = rememberScrollState(((first(0) - EDGE) * density).toInt().coerceAtLeast(0))
    val down = rememberScrollState(((first(1) - EDGE) * density).toInt().coerceAtLeast(0))
    BoxWithConstraints(modifier.fillMaxWidth().clip(CARD).background(look.group).border(1.dp, look.hairline, CARD)) {
        val (wide, tall) = maxWidth.value to maxHeight.value
        Box(Modifier.fillMaxSize().horizontalScroll(across).verticalScroll(down)) {
            Box(Modifier.size(maxOf(wide, minOf(width, last(0) + FREE)).dp, maxOf(tall, minOf(height, last(1) + FREE)).dp)) {
                items.forEachIndexed { ix, item -> key(item.getString("key")) { Card(item, frames[ix], width, height, doing) } }
            }
        }
        Beyond("chevron-left", "Show What Lies to the Left", Alignment.CenterStart, across, -wide, first(0))
        Beyond("chevron-right", "Show What Lies to the Right", Alignment.CenterEnd, across, wide, last(0))
        Beyond("chevron-up", "Show What Lies Above", Alignment.TopCenter, down, -tall, first(1))
        Beyond("chevron-down", "Show What Lies Below", Alignment.BottomCenter, down, tall, last(1))
    }
}

/** Scrolls most of the board's length [far] on, while what lies there ends at [end], both in dp. */
@Composable
private fun BoxScope.Beyond(glyph: String, label: String, at: Alignment, scroll: ScrollState, far: Float, end: Float) {
    val look = LocalLook.current
    val density = LocalDensity.current.density
    val scope = rememberCoroutineScope()
    val more by remember(scroll, far, end, density) { derivedStateOf { if (far < 0) end * density < scroll.value else end * density > scroll.value + far * density } }
    if (!more) return
    Box(Modifier.align(at).padding(6.dp).background(look.chosen, CircleShape).border(1.dp, look.hairline, CircleShape)) {
        Small(glyph, label, ink = look.text) {
            scope.launch { scroll.scroll(far * density * 0.8f, look.still) }
        }
    }
}

private suspend fun ScrollState.scroll(by: Float, still: Boolean) {
    if (still) scrollBy(by) else animateScrollBy(by)
}

@Composable
private fun Card(item: JSONObject, frame: List<Float>, width: Float, height: Float, doing: Doing) {
    val look = LocalLook.current
    val density = LocalDensity.current.density
    val (x, y, w, h) = frame
    var by by remember { mutableStateOf(Offset.Zero) }
    val drop by rememberUpdatedState {
        doing.send(item.getJSONObject("move"), "x" to by.x.toDouble(), "y" to by.y.toDouble())
        by = Offset.Zero
    }
    Column(
        Modifier
            .absoluteOffset((x + by.x).coerceIn(0f, maxOf(0f, width - w)).dp, (y + by.y).coerceIn(0f, maxOf(0f, height - h)).dp)
            .size(w.dp, h.dp)
            .semantics { isTraversalGroup = true }
            .clip(CARD)
            .background(look.chosen)
            .border(1.dp, look.hairline, CARD),
    ) {
        Row(
            Modifier.fillMaxWidth().heightIn(min = TOUCH).pointerInput(Unit) { detectDragGestures(onDragEnd = { drop() }, onDragCancel = { by = Offset.Zero }) { _, step -> by += step / density } },
            verticalAlignment = Alignment.CenterVertically,
        ) {
            val moves = item.objects("moves").map { move ->
                CustomAccessibilityAction(move.getString("label")) {
                    doing.send(move.getJSONObject("call"))
                    true
                }
            }
            val name = item.getString("name")
            Words(name, 13f, look.muted, Modifier.weight(1f).padding(start = 12.dp).semantics { customActions = moves }, lines = 2)
            for (act in item.objects("acts")) Small(act.getString("glyph"), act.getString("spoken"), ink = if (act.optBoolean("on")) look.accentText else look.muted) { doing.run(act) }
        }
        LocalPictures.current.named(item.words("image"))?.let { Image(it, null, Modifier.fillMaxSize().alpha(if (item.getBoolean("busy")) 0.5f else 1f), Alignment.TopCenter, ContentScale.Crop) }
        item.words("text")?.let { Words(it, 14.5f, look.text, Modifier.verticalScroll(rememberScrollState()).padding(start = 12.dp, end = 12.dp, bottom = 10.dp)) }
    }
}

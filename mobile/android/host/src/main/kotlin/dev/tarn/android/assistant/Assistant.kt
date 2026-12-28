// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

package dev.tarn.android.assistant

import androidx.activity.compose.BackHandler
import androidx.compose.animation.core.Animatable
import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.Orientation
import androidx.compose.foundation.gestures.draggable
import androidx.compose.foundation.gestures.rememberDraggableState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.displayCutout
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.ime
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.systemBars
import androidx.compose.foundation.layout.union
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.platform.LocalWindowInfo
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextDirection
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import dev.tarn.android.glass.Glass
import dev.tarn.android.glass.rounded
import dev.tarn.android.phone.Grown
import dev.tarn.android.phone.Label
import dev.tarn.android.phone.Look
import dev.tarn.android.phone.Presence
import dev.tarn.android.phone.TOUCH
import dev.tarn.android.phone.color
import dev.tarn.android.phone.control
import dev.tarn.android.phone.floating
import dev.tarn.android.phone.motion
import dev.tarn.android.phone.objects
import dev.tarn.android.phone.words
import dev.tarn.android.screens.Asking
import dev.tarn.android.screens.Doing
import dev.tarn.android.settings.Glyph
import dev.tarn.android.shell.Core
import dev.tarn.android.shell.PageStage
import kotlinx.coroutines.launch
import org.json.JSONObject

/** From this width on the assistant floats beside the page, which stays in use. */
private val BESIDE = 600.dp
private val WIDTH = 392.dp
private val MARGIN = 12.dp
private val TALL = 640.dp

/** What the parts of the panel draw with; [fill] and [onFill] are those of its one main button. */
internal class Kit(val look: Look, val fill: Color, val onFill: Color, val doing: Doing, val back: () -> Unit)

private data class Shown(val panel: JSONObject, val chat: JSONObject, val answer: JSONObject)

@Composable
internal fun beside(): Boolean = with(LocalDensity.current) { LocalWindowInfo.current.containerSize.width.toDp() } >= BESIDE

/** The place at the end side of a wide window, clear of what lies along its edges. */
internal fun Density.side(screen: IntSize, left: Int, top: Int, right: Int, bottom: Int, mirrored: Boolean): Rect {
    val margin = MARGIN.toPx()
    val width = minOf(WIDTH.toPx() * maxOf(1f, fontScale), (screen.width - left - right) / 2f)
    val x = if (mirrored) left + margin else screen.width - right - margin - width
    return Rect(x, top + margin, x + width, maxOf(top + margin, screen.height - bottom - margin))
}

@Composable
private fun placed(stage: PageStage): Density.(IntSize) -> Rect {
    val insets = WindowInsets.systemBars.union(WindowInsets.ime).union(WindowInsets.displayCutout)
    val direction = LocalLayoutDirection.current
    return { screen -> side(screen, insets.getLeft(this, direction), maxOf(insets.getTop(this), stage.above), insets.getRight(this, direction), maxOf(insets.getBottom(this), stage.covered), direction == LayoutDirection.Rtl) }
}

/** The chat with the assistant: a sheet from the bottom, or [beside] the page. Everything it says and offers is the core's. */
@Composable
internal fun Assistant(core: Core, stage: PageStage, look: Look, presence: Presence, from: Rect, beside: Boolean, show: (String) -> Unit) {
    val theme by core.part("theme")
    val panel by core.part("assistant")
    val chat by core.part("chat")
    val answer by core.part("answer")
    var shown by remember { mutableStateOf(Shown(panel, chat, answer)) }
    if (panel.optBoolean("open")) shown = Shown(panel, chat, answer)
    val doing = remember(core) { Doing(core, show) }
    val kit = remember(look, theme) { theme.getJSONObject("colors").let { Kit(look, it.color("accent"), it.color("onAccent"), doing) { core.back() } } }
    val glass = remember(look.card, look.light) { Glass.card(look.card, look.light) }
    val scope = rememberCoroutineScope()
    val down = remember { Animatable(0f) }
    val far = with(LocalDensity.current) { 90.dp.toPx() }
    val close = { doing.run(shown.panel.getJSONObject("close")) }
    LaunchedEffect(panel.optBoolean("open")) { if (panel.optBoolean("open")) down.snapTo(0f) }
    DisposableEffect(stage, beside) { onDispose { stage.asking = false } }
    Grown(stage, glass, "Assistant", from, 24.dp, if (beside) 26.dp else 32.dp, presence, look.still, close, if (beside) placed(stage) else floating(TALL) { down.value }, modal = !beside) {
        BackHandler(onBack = kit.back)
        Column(Modifier.fillMaxSize().onFocusChanged { stage.asking = it.hasFocus }.padding(horizontal = 12.dp).padding(top = if (beside) 8.dp else 0.dp, bottom = 12.dp)) {
            if (!beside) Box(
                Modifier.fillMaxWidth().height(24.dp).draggable(
                    rememberDraggableState { by -> scope.launch { down.snapTo(maxOf(0f, down.value + by)) } },
                    Orientation.Vertical,
                    onDragStopped = { speed -> if (down.value > far || speed > 5 * far) close() else down.animateTo(0f, motion(look.still)) },
                ),
                Alignment.TopCenter,
            ) { Box(Modifier.padding(top = 10.dp).size(38.dp, 5.dp).background(look.text.copy(alpha = if (look.light) 0.24f else 0.36f), rounded(3.dp))) }
            Head(kit, shown.panel)
            val closed = shown.panel.words("closed")
            if (closed != null) Label(closed, 16f, look.text, Modifier.padding(8.dp), lines = Int.MAX_VALUE)
            else {
                val pane = shown.panel.optJSONObject("pane")
                val commands = shown.panel.optJSONObject("commands")
                Box(Modifier.weight(1f).fillMaxWidth()) {
                    if (pane != null) Pane(kit, pane)
                    else if (commands != null) Commands(kit, commands)
                    else Talk(kit, shown.panel, shown.chat, shown.answer)
                }
                Composer(kit, shown.panel)
            }
        }
    }
    Asking(core, doing)
}

@Composable
private fun Head(kit: Kit, panel: JSONObject) = Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
    Label(panel.getString("title"), 18f, kit.look.text, Modifier.weight(1f).padding(start = 8.dp).semantics { heading() }, FontWeight.SemiBold, direction = TextDirection.Content)
    for (act in panel.optJSONArray("head").objects() + panel.getJSONObject("close")) Tap(kit, act)
}

/** An act as its glyph alone, tinted while what it opens is open. */
@Composable
internal fun Tap(kit: Kit, act: JSONObject, size: Dp = 20.dp) = Box(
    Modifier
        .size(TOUCH)
        .then(if (act.has("on")) Modifier.semantics { selected = act.getBoolean("on") } else Modifier)
        .background(if (act.optBoolean("on")) kit.look.tile else Color.Transparent, rounded(24.dp))
        .control(kit.look, 24.dp, act.getString("label")) { kit.doing.run(act) },
    Alignment.Center,
) { Glyph(act.getString("glyph"), size, kit.look.text) }

/** An act in words. */
@Composable
internal fun Pill(kit: Kit, act: JSONObject, modifier: Modifier = Modifier) = Box(modifier.control(kit.look, 24.dp, null) { kit.doing.run(act) }.padding(vertical = 5.dp)) {
    Row(
        Modifier.background(kit.look.tile, rounded(19.dp)).padding(horizontal = 14.dp, vertical = 9.dp),
        Arrangement.spacedBy(7.dp),
        Alignment.CenterVertically,
    ) {
        act.words("glyph")?.let { Glyph(it, 16.dp, kit.look.text) }
        Label(act.getString("label"), 14.5f, kit.look.text, weight = FontWeight.Medium, lines = 2)
    }
}

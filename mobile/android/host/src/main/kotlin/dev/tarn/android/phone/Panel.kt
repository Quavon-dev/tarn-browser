// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

package dev.tarn.android.phone

import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.Orientation
import androidx.compose.foundation.gestures.draggable
import androidx.compose.foundation.gestures.rememberDraggableState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.layout.boundsInRoot
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.disabled
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.toggleableState
import androidx.compose.ui.state.ToggleableState
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import dev.tarn.android.cards.Glyph
import dev.tarn.android.glass.Glass
import dev.tarn.android.glass.rounded
import dev.tarn.android.settings.LocalFiles
import dev.tarn.android.shell.Core
import dev.tarn.android.shell.PageStage
import dev.tarn.android.shell.SETTINGS
import dev.tarn.android.shell.SITE
import kotlinx.coroutines.launch
import org.json.JSONObject

private val CORNER = 16.dp

/** What takes a picture of the page at the size it is shown at. */
private val SIZED = setOf("captureElement", "clipToEasel")

internal fun PageStage.sized(call: JSONObject, density: Float): JSONObject = placed().let { call.put("width", it.width / density).put("height", it.height / density) }

/** How far the buttons beside the title reach past the rest, so their glyphs line up with it. */
private val INSET = 12.dp
private val SHIELD = Color(0xff2f5bb8)
private val GEAR = Color(0xff6b7179)

/** Everything for the open page: what is used most at once, the rest behind More. */
@Composable
internal fun Panel(core: Core, stage: PageStage, state: PhoneState, panel: JSONObject, page: JSONObject, presence: Presence, from: Rect, close: () -> Unit, open: (String) -> Unit, near: Boolean = false, held: (Rect) -> Unit = {}) {
    val look = state.look
    val glass = remember(look.card, look.light) { Glass.card(look.card, look.light) }
    val scope = rememberCoroutineScope()
    val down = remember { Animatable(0f) }
    var more by remember { mutableStateOf(false) }
    val density = LocalDensity.current
    val files = LocalFiles.current
    var content by remember { mutableFloatStateOf(0f) }
    val tall by animateFloatAsState(content, motion(look.still), label = "tall")
    val far = with(density) { 80.dp.toPx() }
    fun run(act: Act) = act.opens?.let(open) ?: act.call?.let {
        close()
        if (act.pick != null) files.pick(act.pick) { path, name -> core.call(it.put("path", path).put("name", name)) }
        else core.call(if (it.optString("do") in SIZED) stage.sized(it, density.density) else it)
    }
    LaunchedEffect(Unit) { down.snapTo(0f) }
    Box(Modifier.fillMaxSize().graphicsLayer { alpha = presence.value.coerceIn(0f, 1f) }.background(Color.Black.copy(alpha = 0.133f)))
    val tallest = with(density) { (if (tall > 0f) tall else 380.dp.toPx() * fontScale).toDp() / maxOf(1f, fontScale) }
    Grown(stage, glass, "Page Menu", from, 24.dp, 34.dp, presence, look.still, close, floating(tallest, from.takeIf { near }) { down.value }) {
        Column(Modifier.fillMaxSize()) {
            Box(
                Modifier
                    .fillMaxWidth()
                    .height(27.dp)
                    .draggable(
                        rememberDraggableState { by -> scope.launch { down.snapTo(down.value + if (down.value + by < 0f) by * 0.3f else by) } },
                        Orientation.Vertical,
                        onDragStopped = { speed ->
                            if (down.value > far || speed > far * 8) close()
                            else {
                                if (down.value < 0f || speed < -far * 4) more = true
                                down.animateTo(0f, motion(look.still))
                            }
                        },
                    )
                    .clearAndSetSemantics {},
                Alignment.Center,
            ) { Box(Modifier.size(36.dp, 5.dp).background(look.text.copy(alpha = 0.25f), rounded(3.dp))) }
            Column(
                Modifier.weight(1f, fill = false).verticalScroll(rememberScrollState()).onSizeChanged { content = it.height + with(density) { 27.dp.toPx() } }.padding(start = 16.dp - INSET, end = 16.dp - INSET, bottom = 22.dp),
                Arrangement.spacedBy(14.dp),
            ) {
                val tiles = panel.optJSONArray("tiles").objects().map(::act)
                Steps(core, panel, tiles.firstOrNull { it.id == "copyLink" }, look, ::run) { opens, from ->
                    held(from)
                    open(opens)
                }
                Tiles(panel, tiles, look, ::run)
                val rest = panel.optJSONArray("more").objects().map(::act)
                Group(look) {
                    val level = page.optJSONArray("levels").objects().firstOrNull { it.getString("id") == page.words("level") }?.getString("name")
                    if (page.optJSONObject("site") != null) add { Line(look, "shield", "Site Settings", SHIELD, level) { open(SITE) } }
                    rest.firstOrNull { it.opens == SETTINGS }?.let { add { Line(look, it.glyph, it.label, GEAR) { run(it) } } }
                    if (!more) add { Line(look, "ellipsis", "More", GEAR, tail = "chevron-down") { more = true } }
                }
                if (more) More(core, panel, tiles, rest.filter { it.opens != SETTINGS }, look, ::run)
            }
        }
    }
}

/** Back, forward, the page's title, which opens its address, its link and reload. */
@Composable
private fun Steps(core: Core, panel: JSONObject, link: Act?, look: Look, run: (Act) -> Unit, hold: (String, Rect) -> Unit) {
    val held = panel.optJSONArray("steps").objects().map { it.optJSONObject("held")?.words("opens") }
    val steps = panel.optJSONArray("steps").objects().map(::act)
    val mirrored = LocalLayoutDirection.current == LayoutDirection.Rtl
    Row(Modifier.fillMaxWidth(), Arrangement.SpaceBetween, Alignment.CenterVertically) {
        for (ix in 0..1) steps.getOrNull(ix)?.let { step -> Step(step, look, mirrored, run, held[ix]?.let { opens -> { from -> hold(opens, from) } }) }
        Box(
            Modifier.weight(1f, fill = false).padding(horizontal = 6.dp).widthIn(max = 190.dp).heightIn(min = 40.dp).background(look.tile, rounded(20.dp)).semantics { heading() }.control(look, 20.dp, panel.getString("edits")) {
                core.call(command("field", "new" to false))
            }.padding(horizontal = 18.dp),
            Alignment.Center,
        ) { Label(panel.getString("title"), 15.5f, look.text, Modifier.clearAndSetSemantics {}, FontWeight.SemiBold) }
        link?.let { Step(it.copy(glyph = "link"), look, false, run) }
        steps.getOrNull(2)?.let { Step(it, look, false, run) }
    }
}

@Composable
private fun Step(act: Act, look: Look, mirrored: Boolean, run: (Act) -> Unit, hold: ((Rect) -> Unit)? = null) {
    var at by remember { mutableStateOf(Rect.Zero) }
    Box(
        Modifier.size(TOUCH).onGloballyPositioned { at = it.boundsInRoot() }.graphicsLayer { if (mirrored) scaleX = -1f }.pressed(act.enabled, look, 24.dp, act.label, hold?.let { { it(at) } }) { run(act) },
        Alignment.Center,
    ) { Glyph(act.glyph, 21.dp, look.text) }
}

@Composable
private fun Tiles(panel: JSONObject, tiles: List<Act>, look: Look, run: (Act) -> Unit) =
    Row(Modifier.fillMaxWidth().padding(horizontal = INSET), Arrangement.spacedBy(9.dp)) {
        val each = Modifier.weight(1f)
        tiles.firstOrNull { it.id == "find" }?.let { Square(it.glyph, "Find in Page", look, each, it.enabled) { run(it) } }
        for (name in listOf("pin", "favorite")) panel.optJSONObject(name)?.let { keep ->
            val act = act(keep)
            Square(act.glyph, act.label, look, each, act.enabled, keep.getBoolean("on")) { run(act) }
        }
        tiles.firstOrNull { it.id == "share" }?.let { Square(it.glyph, it.label, look, each, it.enabled) { run(it) } }
    }

@Composable
private fun Square(glyph: String, label: String, look: Look, modifier: Modifier, enabled: Boolean, on: Boolean? = null, press: () -> Unit) =
    Column(modifier.semantics { if (on != null) toggleableState = ToggleableState(on) }.pressed(enabled, look, CORNER, label, press = press), Arrangement.spacedBy(5.dp), Alignment.CenterHorizontally) {
        Box(Modifier.fillMaxWidth().height(58.dp).background(if (on == true) look.accent.copy(alpha = 0.24f) else look.tile, rounded(CORNER)), Alignment.Center) { Glyph(glyph, 22.dp, look.text) }
        Label(label, 11.5f, look.text, Modifier.clearAndSetSemantics {}, align = TextAlign.Center, lines = 2)
    }

@Composable
private fun More(core: Core, panel: JSONObject, tiles: List<Act>, rest: List<Act>, look: Look, run: (Act) -> Unit) {
    fun acts(name: String) = panel.optJSONArray(name).objects().map(::act)
    Group(look) {
        tiles.firstOrNull { it.id == "reader" }?.let { add { Line(look, it.glyph, it.label, enabled = it.enabled) { run(it) } } }
        panel.optJSONObject("save")?.let(::act)?.let { add { Line(look, "bookmark", it.label) { run(it) } } }
        panel.optJSONObject("dark")?.let { dark ->
            val on = dark.getBoolean("on")
            add { Line(look, dark.getString("glyph"), dark.getString("label"), on = on) { core.call(dark.getJSONObject("call")) } }
        }
        panel.optJSONObject("zoom")?.let { add { Zoom(core, it, look) } }
        panel.optJSONObject("responsive")?.let { size -> add { Line(look, "smartphone", size.getString("label"), value = size.getString("value")) { core.call(size.getJSONObject("call")) } } }
    }
    for (group in listOf(acts("capture"), acts("acts"), acts("extensions"), acts("library"), rest)) if (group.isNotEmpty()) Group(look) {
        for (act in group) add { Line(look, act.glyph, act.label, value = act.count, enabled = act.enabled, mark = if (act.opens == "downloads") ({ Downloads(act.ring, look, 28.dp, 18.dp, look.text) }) else null, spoken = act.ring?.label) { run(act) } }
    }
}

@Composable
private fun Zoom(core: Core, zoom: JSONObject, look: Look) = Row(Modifier.fillMaxWidth().heightIn(min = 50.dp).padding(start = 14.dp, end = 4.dp), Arrangement.spacedBy(12.dp), Alignment.CenterVertically) {
    Box(Modifier.size(28.dp), Alignment.Center) { Glyph("zoom-in", 20.dp, look.text) }
    Label(zoom.getString("label"), 16f, look.text, Modifier.weight(1f), FontWeight.Medium)
    for ((name, face) in listOf("out" to "minus", "reset" to null, "in" to "plus")) {
        val step = zoom.getJSONObject(name)
        val value = zoom.getString("value")
        Box(Modifier.heightIn(min = TOUCH).widthIn(min = TOUCH).control(look, 24.dp, if (face == null) "$value, ${step.getString("label")}" else step.getString("label")) { core.call(step.getJSONObject("call")) }, Alignment.Center) {
            if (face == null) Label(value, 15f, look.text, Modifier.clearAndSetSemantics {}, FontWeight.Medium) else Glyph(face, 19.dp, look.text)
        }
    }
}

@Composable
private fun Group(look: Look, rows: MutableList<@Composable () -> Unit>.() -> Unit) = Column(Modifier.padding(horizontal = INSET).fillMaxWidth().clip(rounded(CORNER)).background(look.tile)) {
    buildList(rows).forEachIndexed { ix, row ->
        if (ix > 0) Box(Modifier.fillMaxWidth().height(0.5.dp).background(look.text.copy(alpha = 0.14f)))
        row()
    }
}

/** A row of the panel: its glyph on a [badge] of its own colour or plain, and at its end a value, a switch or a [tail]. */
@Composable
private fun Line(look: Look, glyph: String, label: String, badge: Color? = null, value: String? = null, enabled: Boolean = true, on: Boolean? = null, tail: String? = null, mark: (@Composable () -> Unit)? = null, spoken: String? = null, press: () -> Unit) = Row(
    Modifier.fillMaxWidth().heightIn(min = 50.dp).semantics { if (on != null) { role = Role.Switch; toggleableState = ToggleableState(on) } }.pressed(enabled, look, 12.dp, spoken, press = press).padding(horizontal = 14.dp, vertical = 6.dp),
    Arrangement.spacedBy(12.dp),
    Alignment.CenterVertically,
) {
    Box(Modifier.size(28.dp).background(badge ?: Color.Transparent, rounded(8.dp)), Alignment.Center) {
        if (mark != null) mark() else Glyph(glyph, if (badge == null) 20.dp else 16.dp, if (badge == null) look.text else Color.White)
    }
    Label(label, 16f, look.text, Modifier.weight(1f), FontWeight.Medium, lines = 2)
    if (value != null) Label(value, 14f, look.text)
    if (on != null) Toggle(on, look)
    if (tail != null) Glyph(tail, 18.dp, look.text)
}

@Composable
private fun Toggle(on: Boolean, look: Look) = Box(
    Modifier.size(48.dp, 28.dp).background(if (on) look.accent else look.text.copy(alpha = 0.25f), rounded(14.dp)).padding(3.dp),
    if (on) Alignment.CenterEnd else Alignment.CenterStart,
) { Box(Modifier.size(22.dp).background(Color.White, rounded(11.dp))) }

private fun Modifier.pressed(enabled: Boolean, look: Look, corner: Dp, name: String?, hold: (() -> Unit)? = null, press: () -> Unit) =
    if (enabled) control(look, corner, name, hold, "Page History", press) else alpha(0.35f).semantics(mergeDescendants = true) { disabled() }

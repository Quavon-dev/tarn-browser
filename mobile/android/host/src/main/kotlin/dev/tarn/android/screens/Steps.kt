// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

package dev.tarn.android.screens

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.focusable
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.horizontalDrag
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.input.key.KeyEventType
import androidx.compose.ui.input.key.key
import androidx.compose.ui.input.key.onKeyEvent
import androidx.compose.ui.input.key.type
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.semantics.ProgressBarRangeInfo
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.progressBarRangeInfo
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.setProgress
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import dev.tarn.android.Browser
import dev.tarn.android.glass.fit
import dev.tarn.android.settings.Glyph
import dev.tarn.android.settings.Grouped
import dev.tarn.android.settings.Heading
import dev.tarn.android.settings.LocalActs
import dev.tarn.android.settings.LocalLook
import dev.tarn.android.settings.LocalRing
import dev.tarn.android.settings.Row as Setting
import dev.tarn.android.settings.Small
import dev.tarn.android.settings.TOUCH
import dev.tarn.android.settings.Trail
import dev.tarn.android.settings.Words
import dev.tarn.android.settings.beneath
import dev.tarn.android.settings.color
import dev.tarn.android.settings.objects
import dev.tarn.android.settings.pressed
import dev.tarn.android.settings.rememberActs
import dev.tarn.android.settings.touched
import dev.tarn.android.settings.words
import dev.tarn.android.shell.Core
import org.json.JSONObject

private val ROOMY = 700.dp
private val QUESTIONS = 520.dp
private const val UP_NEXT = 0.75f

/** One question of "Set up every detail": beside its live preview where there is room, else above it. */
@Composable
internal fun Steps(core: Core, setup: JSONObject, step: JSONObject, doing: Doing) = BoxWithConstraints(Modifier.fillMaxSize().background(LocalLook.current.backdrop)) {
    val look = LocalLook.current
    val roomy = maxWidth >= ROOMY
    val shape = RoundedCornerShape(look.corner.fit())
    Row(Modifier.padding(start = 8.dp, top = 4.dp, end = 8.dp, bottom = 8.dp + beneath()).fillMaxSize().clip(shape).background(look.sheeted).border(1.dp, look.hairline, shape)) {
        Column(if (roomy) Modifier.width(QUESTIONS).fillMaxHeight() else Modifier.fillMaxSize()) { Questions(core, setup, step, roomy, doing) }
        if (roomy) StepStage(step, true, Modifier.weight(1f).fillMaxHeight().padding(12.dp))
    }
}

@Composable
private fun ColumnScope.Questions(core: Core, setup: JSONObject, step: JSONObject, roomy: Boolean, doing: Doing) {
    val look = LocalLook.current
    val (at, count) = step.getInt("at") to step.getInt("count")
    Row(Modifier.fillMaxWidth().padding(start = 16.dp, end = 8.dp, top = 12.dp), verticalAlignment = Alignment.CenterVertically) {
        Words(step.getString("progress"), 12f, look.muted, Modifier.weight(1f))
        val close = setup.getJSONObject("close")
        Small("close", close.getString("label"), ink = look.text) { doing.run(close) }
    }
    Row(Modifier.fillMaxWidth().padding(horizontal = 16.dp).padding(top = 4.dp).clearAndSetSemantics {}, Arrangement.spacedBy(4.dp)) {
        repeat(count) { Box(Modifier.weight(1f).height(4.dp).background(if (it < at) look.accent.copy(alpha = 0.55f) else if (it == at) look.accent else look.text.copy(alpha = 0.12f), CircleShape)) }
    }
    key(at) {
        Box(Modifier.weight(1f).padding(top = 12.dp)) {
            Column(Modifier.fillMaxSize().verticalScroll(rememberScrollState()).risen(0).padding(horizontal = 16.dp).padding(bottom = 24.dp)) {
                Heading(step.getString("title"), if (roomy) 28f else 26f)
                Words(step.getString("note"), 13f, look.muted, Modifier.padding(top = 8.dp, bottom = 16.dp))
                for ((ix, group) in step.objects("groups").withIndex()) Group(core, group, ix, doing)
                step.optJSONObject("colour")?.let { Colour(it, doing) }
                step.optJSONObject("thickness")?.let { Box(Modifier.padding(top = 16.dp)) { Slider(it, doing) } }
                setup.words("error")?.let { Error(it) }
                if (!roomy) StepStage(step, false, Modifier.padding(top = 24.dp).fillMaxWidth())
                step.optJSONObject("next")?.takeIf { roomy }?.let { next ->
                    Column(Modifier.padding(top = 32.dp).alpha(UP_NEXT), Arrangement.spacedBy(4.dp)) {
                        Words(next.getString("label"), 12f, look.muted, weight = FontWeight.SemiBold)
                        Words(next.getString("title"), 20f, look.muted, weight = FontWeight.Medium)
                        Words(next.getString("note"), 12f, look.muted)
                    }
                }
            }
            Box(Modifier.align(Alignment.BottomCenter).fillMaxWidth().height(24.dp).background(Brush.verticalGradient(listOf(look.sheeted.copy(alpha = 0f), look.sheeted))))
        }
    }
    Row(Modifier.fillMaxWidth().background(look.text.copy(alpha = 0.035f)).padding(horizontal = 16.dp, vertical = 14.dp), Arrangement.spacedBy(8.dp), Alignment.CenterVertically) {
        val back = step.getJSONObject("back")
        Box(Modifier.background(look.raised, CircleShape).border(1.dp, look.hairline, CircleShape)) { Small("back", back.getString("label"), ink = look.text) { doing.run(back) } }
        Onward(step.getJSONObject("primary"), Modifier.weight(1f), doing)
        step.optJSONObject("skip")?.let { skip -> Aside(skip, doing) }
    }
}

/** A step's main button, with a sheen from its top and a glow of the accent under it. */
@Composable
private fun Onward(act: JSONObject, modifier: Modifier, doing: Doing) {
    val look = LocalLook.current
    Box(
        modifier.heightIn(min = TOUCH).shade(24.dp, look.accent.copy(alpha = 0.45f), 4.dp, 12.dp, (-2).dp).background(look.accent, CircleShape).background(Brush.verticalGradient(listOf(Color(0x24ffffff), Color(0x00ffffff))), CircleShape)
            .pressed(shape = CircleShape) { doing.run(act) }.padding(horizontal = 16.dp, vertical = 8.dp),
        Alignment.Center,
    ) { Words(act.getString("label"), 15f, look.onAccent, weight = FontWeight.Medium, align = TextAlign.Center) }
}

@Composable
private fun Aside(act: JSONObject, doing: Doing) =
    Box(Modifier.heightIn(min = TOUCH).background(LocalLook.current.control, CircleShape).pressed(shape = CircleShape) { doing.run(act) }.padding(horizontal = 16.dp), Alignment.Center) { Words(act.getString("label"), 15f, LocalLook.current.text) }

@Composable
private fun Group(core: Core, group: JSONObject, ix: Int, doing: Doing) {
    val rows = group.objects("rows")
    val style = group.getString("style")
    group.getString("title").takeIf(String::isNotEmpty)?.let { Words(it, 12f, LocalLook.current.muted, Modifier.padding(top = if (ix == 0) 0.dp else 16.dp, bottom = 4.dp).semantics { heading() }, FontWeight.SemiBold) }
    if (style == "tile") return Tiles(rows, doing)
    val acts = rememberActs(core, remember { Trail {} })
    CompositionLocalProvider(LocalActs provides acts) {
        Column(if (style == "choice") Modifier.selectableGroup() else Modifier) {
            for ((ix, row) in rows.withIndex()) Grouped(ix == 0, ix == rows.lastIndex) {
                when (style) {
                    "switch" -> Setting(JSONObject(row.toString()).put("kind", "switch").put("on", row.getBoolean("chosen")))
                    "choice" -> Option(row, doing)
                    else -> Line(row)
                }
            }
        }
    }
}

@Composable
private fun Option(row: JSONObject, doing: Doing) {
    val look = LocalLook.current
    val chosen = row.getBoolean("chosen")
    val source = remember { MutableInteractionSource() }
    Row(
        Modifier.fillMaxWidth().then(if (chosen) Modifier.background(Brush.horizontalGradient(listOf(look.accent.copy(alpha = 0.12f), look.accent.copy(alpha = 0.04f)))) else Modifier).touched(source, LocalRing.current)
            .selectable(chosen, source, null, role = Role.RadioButton) { doing.run(row) }.heightIn(min = TOUCH).padding(horizontal = 14.dp, vertical = 12.dp),
        Arrangement.spacedBy(11.dp),
        Alignment.CenterVertically,
    ) {
        Box(Modifier.align(Alignment.Top).padding(top = 2.dp).size(16.dp).then(if (chosen) Modifier.shade(8.dp, look.accent.copy(alpha = 0.2f), 0.dp, 0.dp, 3.dp).border(5.dp, look.accent, CircleShape) else Modifier.border(1.5.dp, look.muted, CircleShape)))
        row.optJSONObject("logo")?.let { Logo(it, 24.dp) }
        Column(Modifier.weight(1f)) {
            Words(row.getString("label"), 15f, look.text)
            row.getString("note").takeIf(String::isNotEmpty)?.let { Words(it, 14f, look.muted) }
        }
    }
}

@Composable
private fun Line(row: JSONObject) = Row(Modifier.fillMaxWidth().semantics(true) {}.heightIn(min = 40.dp).padding(horizontal = 14.dp, vertical = 9.dp), Arrangement.spacedBy(10.dp), Alignment.CenterVertically) {
    val look = LocalLook.current
    Glyph("check", 14.dp, look.accentText)
    Words(row.getString("label"), 14f, look.muted, Modifier.weight(1f))
    Words(row.getString("note"), 15f, look.text, Modifier.weight(1.5f), FontWeight.Medium, TextAlign.End)
}

/** Tiles to pick, the chosen ones on the accent's wash inside its ring, with a check. */
@Composable
private fun Tiles(rows: List<JSONObject>, doing: Doing) = BoxWithConstraints {
    val look = LocalLook.current
    val across = if (LocalDensity.current.fontScale > 1.4f) 2 else if (maxWidth < 350.dp) 3 else 4
    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        for (line in rows.chunked(across)) Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            for (row in line) {
                val chosen = row.getBoolean("chosen")
                val source = remember { MutableInteractionSource() }
                val shape = RoundedCornerShape(12.dp)
                Box(
                    Modifier.weight(1f).then(if (chosen) Modifier.shade(12.dp, look.accent.copy(alpha = 0.5f), 4.dp, 12.dp, (-4).dp) else Modifier).background(look.group, shape)
                        .then(if (chosen) Modifier.background(Brush.verticalGradient(listOf(look.accent.copy(alpha = 0.16f), look.accent.copy(alpha = 0.05f))), shape) else Modifier)
                        .border(if (chosen) 1.5.dp else 1.dp, if (chosen) look.accent else look.hairline, shape).touched(source, shape).toggleable(chosen, source, null, role = Role.Checkbox) { doing.run(row) },
                ) {
                    Column(Modifier.fillMaxWidth().heightIn(min = 92.dp).padding(horizontal = 4.dp, vertical = 8.dp), Arrangement.spacedBy(8.dp, Alignment.CenterVertically), Alignment.CenterHorizontally) {
                        Logo(row.getJSONObject("logo"), 36.dp)
                        Words(row.getString("label"), 12f, look.text, align = TextAlign.Center, lines = 2)
                    }
                    if (chosen) Box(Modifier.align(Alignment.TopEnd).padding(6.dp).size(16.dp).background(look.accent, CircleShape), Alignment.Center) { Glyph("check", 10.dp, look.onAccent) }
                }
            }
            repeat(across - line.size) { Spacer(Modifier.weight(1f)) }
        }
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun Colour(colour: JSONObject, doing: Doing) = Column(verticalArrangement = Arrangement.spacedBy(16.dp)) {
    val look = LocalLook.current
    Dots(colour.objects("swatches"), doing)
    Column(Modifier.fillMaxWidth().background(look.group, RoundedCornerShape(look.corner.fit())).padding(16.dp), Arrangement.spacedBy(12.dp)) {
        colour.words("title")?.let {
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
                Words(it, 12f, look.muted)
                Dots(colour.objects("colors"), doing, Modifier.weight(1f))
                colour.optJSONObject("change")?.let { change -> Aside(change, doing) }
            }
        }
        for (slider in colour.objects("sliders")) Slider(slider, doing)
        for (name in listOf("directions", "schemes")) colour.optJSONObject(name)?.let { set ->
            Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
                Words(set.getString("label"), 12f, look.muted, weight = FontWeight.SemiBold)
                Row(Modifier.fillMaxWidth().background(look.control, RoundedCornerShape(12.dp)).padding(3.dp).selectableGroup()) {
                    for (option in set.objects("options")) {
                        val chosen = option.getBoolean("chosen")
                        val source = remember { MutableInteractionSource() }
                        val shape = RoundedCornerShape(9.dp)
                        Box(
                            Modifier.weight(1f).heightIn(min = TOUCH).background(if (chosen) look.raised else Color.Transparent, shape)
                                .border(1.dp, if (chosen) look.hairline else Color.Transparent, shape).touched(source, shape).selectable(chosen, source, null, role = Role.RadioButton) { doing.run(option) },
                            Alignment.Center,
                        ) { Words(option.getString("label"), 15f, if (chosen) look.text else look.muted, option.words("spoken")?.let { Modifier.clearAndSetSemantics { contentDescription = it } } ?: Modifier, FontWeight.Medium) }
                    }
                }
            }
        }
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun Dots(dots: List<JSONObject>, doing: Doing, modifier: Modifier = Modifier) = FlowRow(modifier.selectableGroup()) {
    val look = LocalLook.current
    for (dot in dots) {
        val chosen = dot.getBoolean("chosen")
        val source = remember { MutableInteractionSource() }
        Box(Modifier.size(TOUCH).semantics { contentDescription = dot.getString("label") }.touched(source, CircleShape).selectable(chosen, source, null, role = Role.RadioButton) { doing.run(dot) }, Alignment.Center) {
            if (chosen) Box(Modifier.size(40.dp).border(2.dp, look.accentText, CircleShape))
            Box(Modifier.size(32.dp).background(dot.color("color")!!, CircleShape).border(1.dp, look.hairline, CircleShape))
        }
    }
}

/** A strip of the colours it chooses from. The core answers with the value it took. */
@Composable
private fun Slider(slider: JSONObject, doing: Doing) {
    val look = LocalLook.current
    val value = slider.getDouble("value").toFloat()
    val step = slider.getDouble("step").toFloat()
    val colors = slider.getJSONArray("colors").let { all -> List(all.length()) { Color(Browser.argb(all.getString(it))) } }
    val set by rememberUpdatedState { to: Float -> doing.send(slider.getJSONObject("call"), "value" to to.coerceIn(0f, 1f).toDouble()) }
    val mirrored = LocalLayoutDirection.current == LayoutDirection.Rtl
    val source = remember { MutableInteractionSource() }
    Column(verticalArrangement = Arrangement.spacedBy(2.dp)) {
        Words(slider.getString("label"), 12f, look.muted, Modifier.clearAndSetSemantics {}, FontWeight.SemiBold)
        Canvas(
            Modifier.fillMaxWidth().height(TOUCH)
                .semantics {
                    contentDescription = slider.getString("label")
                    progressBarRangeInfo = ProgressBarRangeInfo(value, 0f..1f, (1f / step).toInt() - 1)
                    setProgress { set(it); true }
                }
                .onKeyEvent { event ->
                    val by = when (event.key) {
                        Key.DirectionRight -> step
                        Key.DirectionLeft -> -step
                        else -> return@onKeyEvent false
                    }
                    if (event.type == KeyEventType.KeyDown) set(value + if (mirrored) -by else by)
                    true
                }
                .touched(source, RoundedCornerShape(12.dp)).focusable(interactionSource = source)
                .pointerInput(mirrored) {
                    awaitEachGesture {
                        val down = awaitFirstDown()
                        fun at(x: Float) = ((x - EDGE.toPx()) / (size.width - 2 * EDGE.toPx())).let { if (mirrored) 1f - it else it }
                        set(at(down.position.x))
                        horizontalDrag(down.id) {
                            it.consume()
                            set(at(it.position.x))
                        }
                    }
                },
        ) {
            val edge = EDGE.toPx()
            val high = 22.dp.toPx()
            val shown = if (mirrored) colors.reversed() else colors
            drawRoundRect(Brush.horizontalGradient(shown, edge, size.width - edge), Offset(0f, (size.height - high) / 2), Size(size.width, high), CornerRadius(high / 2))
            val center = Offset(edge + (size.width - 2 * edge) * (if (mirrored) 1f - value else value), size.height / 2)
            drawCircle(Color.Black.copy(alpha = 0.3f), 11.dp.toPx(), center.copy(y = center.y + 0.5.dp.toPx()))
            drawCircle(Color.White, 10.dp.toPx(), center)
        }
    }
}

private val EDGE = 11.dp

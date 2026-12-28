// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

package dev.tarn.android.screens

import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.Easing
import androidx.compose.animation.core.animateDpAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicText
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.paneTitle
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.LineBreak
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.tarn.android.settings.CLOSE
import dev.tarn.android.settings.LocalLook
import dev.tarn.android.settings.ShieldCard
import dev.tarn.android.settings.TOUCH
import dev.tarn.android.settings.Words
import dev.tarn.android.settings.color
import dev.tarn.android.settings.objects
import dev.tarn.android.settings.pressed
import dev.tarn.android.settings.touched
import dev.tarn.android.settings.words
import dev.tarn.android.shell.Core
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import org.json.JSONObject
import kotlin.math.exp

private val WIDE_FROM = 700.dp
private const val RISE_MS = 1000
private val RISES = listOf(0, 120, 240, 380, 550, 750)
private val DOTS_BAND = 56.dp
private val HEAVY = FontWeight(650)

/** The core's `motion::spring`. */
internal val SPRING = Easing { t -> ((1f - (1f + 9f * t) * exp(-9f * t)) / (1f - 10f * exp(-9f))).coerceIn(0f, 1f) }

/** A scene's own colours, which the look chosen in it decides. */
internal class Stage(of: JSONObject) {
    val text = of.color("text")!!
    val muted = of.color("muted")!!
    val glass = of.color("glass")!!
    val line = of.color("line")!!
    val dots = of.color("dots")!!
    val stage = pair(of, "stage")
    val window = pair(of, "window")
    val button = pair(of, "button")
    val side = of.color("side")!!
    val vignette = of.color("vignette")!!
    val stars = of.getBoolean("stars")
    val lamps = pair(of, "glow").toList() + of.color("lowGlow")!!
    val lights = of.getJSONArray("lights").let { all -> List(all.length()) { all.getDouble(it).toFloat() } }

    private fun pair(of: JSONObject, name: String) = of.getJSONArray(name).let { shade(it.getString(0)) to shade(it.getString(1)) }
}

/** The tour's scenes over their stage, stacked on a phone and laid out as on a desktop where there is room. */
@Composable
internal fun Tour(core: Core, setup: JSONObject, scene: JSONObject, doing: Doing) {
    val stage = remember(scene) { Stage(scene.getJSONObject("colors")) }
    val id = scene.getString("id")
    Box(Modifier.fillMaxSize().semantics { paneTitle = scene.getString("title") }) {
        Atmosphere(stage)
        if (id == "hello") Hello(core, scene, stage, doing)
        else BoxWithConstraints(Modifier.fillMaxSize().windowInsetsPadding(WindowInsets.safeDrawing)) {
            val (wide, high) = maxWidth to maxHeight
            val roomy = wide >= WIDE_FROM
            key(id) {
                when (id) {
                    "bring" -> Scene(high, roomy) { Bring(setup, scene, stage, roomy, doing) }
                    "look" -> Scene(high, roomy) { Looks(core, setup, scene, stage, roomy, doing) }
                    "shield" -> Shield(setup, scene, stage, wide, high, roomy, doing)
                    "card" -> Scene(high, roomy) { Card(setup, scene, stage, wide, roomy, doing) }
                }
            }
            Around(scene, stage, doing)
        }
    }
}

/** A scene's column, centred and clear of the brand, Skip and the dots. */
@Composable
private fun Scene(high: Dp, roomy: Boolean, content: @Composable ColumnScope.() -> Unit) = Column(
    Modifier.padding(bottom = if (roomy) 0.dp else DOTS_BAND).fillMaxSize().verticalScroll(rememberScrollState()).heightIn(min = if (roomy) high else high - DOTS_BAND)
        .padding(horizontal = if (roomy) 32.dp else 16.dp).padding(top = if (roomy) 0.dp else 72.dp, bottom = if (roomy) 0.dp else 20.dp),
    Arrangement.Center,
    Alignment.CenterHorizontally,
    content,
)

/** The brand, Skip and the dots of every scene after the opening. */
@Composable
private fun BoxScope.Around(scene: JSONObject, stage: Stage, doing: Doing) {
    Row(Modifier.padding(start = 28.dp, top = 24.dp).clearAndSetSemantics {}, Arrangement.spacedBy(9.dp), Alignment.CenterVertically) {
        Icon(22.dp)
        Told(scene.getString("brand"), 13f, stage.text, weight = FontWeight.SemiBold)
    }
    scene.optJSONObject("skip")?.let { Quiet(it, stage, doing, 12f, Modifier.align(Alignment.TopEnd).padding(end = 16.dp, top = 14.dp)) }
    val still = LocalLook.current.still
    Row(Modifier.align(Alignment.BottomCenter).padding(bottom = DOTS_BAND - TOUCH).selectableGroup()) {
        for (dot in scene.objects("dots")) {
            val chosen = dot.getBoolean("chosen")
            val source = remember { MutableInteractionSource() }
            val wide by animateDpAsState(if (chosen) 22.dp else 6.dp, tween(if (still) 0 else 500, easing = SPRING), label = "dot")
            Box(
                Modifier.widthIn(min = TOUCH).heightIn(min = TOUCH).semantics { contentDescription = dot.getString("label") }.touched(source).selectable(chosen, source, null, role = Role.Tab) { doing.run(dot) },
                Alignment.Center,
            ) { Box(Modifier.size(wide, 6.dp).background(if (chosen) stage.text else stage.dots, CircleShape)) }
        }
    }
}

/** Comes up when a scene opens, [turn] after turn; in place at once with reduced motion. */
@Composable
internal fun Modifier.risen(turn: Int) = risen(RISES[turn], 14.dp)

@Composable
private fun Modifier.risen(after: Int, from: Dp, plays: Boolean = true): Modifier {
    if (LocalLook.current.still || !plays) return this
    val risen = remember { Animatable(0f) }
    LaunchedEffect(Unit) { risen.animateTo(1f, tween(RISE_MS, after, EASE_OUT)) }
    return graphicsLayer {
        alpha = risen.value
        translationY = (1f - risen.value) * from.toPx()
    }
}

@Composable
private fun Told(text: String, size: Float, color: Color, modifier: Modifier = Modifier, weight: FontWeight = FontWeight.Normal, align: TextAlign = TextAlign.Start) =
    Words(text, size, color, modifier, weight, align, lead = CLOSE)

@Composable
private fun Title(text: String, stage: Stage, roomy: Boolean, modifier: Modifier = Modifier, align: TextAlign = TextAlign.Center) {
    val size = if (roomy) 54 else 34
    BasicText(text, modifier.semantics { heading() }, TextStyle(stage.text, size.sp, HEAVY, textAlign = align, lineHeight = (size * CLOSE).sp, lineBreak = LineBreak.Heading))
}

@Composable
private fun Said(text: String, stage: Stage, roomy: Boolean, modifier: Modifier = Modifier, align: TextAlign = TextAlign.Center) =
    Told(text, if (roomy) 17f else 15f, stage.muted, modifier.padding(top = 14.dp).widthIn(max = 520.dp), align = align)

/** The scene's main button, glowing in the look's own colours. */
@Composable
private fun Main(act: JSONObject, stage: Stage, doing: Doing, modifier: Modifier = Modifier) {
    val shape = RoundedCornerShape(25.dp)
    Box(
        modifier.heightIn(min = 50.dp).shade(25.dp, Color(0x995aa8f0), 10.dp, 30.dp, (-10).dp).background(stage.button.first, shape).pressed(shape = shape) { doing.run(act) }.padding(horizontal = 24.dp, vertical = 8.dp),
        Alignment.Center,
    ) { Told(act.getString("label"), 15f, stage.button.second, weight = FontWeight.SemiBold, align = TextAlign.Center) }
}

@Composable
private fun Quiet(act: JSONObject, stage: Stage, doing: Doing, size: Float, modifier: Modifier = Modifier) =
    Box(modifier.heightIn(min = 44.dp).pressed(shape = CircleShape) { doing.run(act) }.padding(horizontal = 12.dp), Alignment.Center) { Told(act.getString("label"), size, stage.muted, align = TextAlign.Center) }

/** Tarn's icon where the glide lands and its name, letter by letter unless the glide has just drawn it, with the way on beneath. */
@Composable
private fun Hello(core: Core, scene: JSONObject, stage: Stage, doing: Doing) = BoxWithConstraints(Modifier.fillMaxSize()) {
    val (wide, high) = maxWidth to maxHeight
    val at = remember(wide, high) { core.call("setup", "act" to "introAt", "width" to wide.value, "height" to high.value) as? JSONObject } ?: return@BoxWithConstraints
    val rising = !scene.getBoolean("glided")
    val (title, text) = scene.getString("title") to scene.getString("text")
    Box(Modifier.fillMaxSize().risen(0, 0.dp, rising)) { Mark(at.getJSONObject("icon")) }
    Box(Modifier.fillMaxSize().semantics(true) { contentDescription = "$title. $text" }) {
        val name = at.getJSONObject("name")
        if (rising && !LocalLook.current.still) Row(Modifier.fillMaxWidth().offset(y = name.points("top")).clearAndSetSemantics {}, Arrangement.Center) {
            title.forEachIndexed { ix, letter -> Drawn(letter.toString(), name.points("size"), stage.text, Modifier.risen(ix * 80, 22.dp), FontWeight.Bold) }
        } else Line(title, name, stage.text, FontWeight.Bold)
        Box(Modifier.fillMaxSize().risen(600, 10.dp, rising)) { Line(text, at.getJSONObject("tagline"), stage.muted) }
    }
    Box(Modifier.fillMaxWidth().offset(y = at.points("button")), Alignment.TopCenter) { Main(scene.getJSONObject("primary"), stage, doing, Modifier.risen(1000, 10.dp, rising)) }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun Bring(setup: JSONObject, scene: JSONObject, stage: Stage, roomy: Boolean, doing: Doing) {
    Title(scene.getString("title"), stage, roomy, Modifier.risen(1))
    Said(scene.getString("text"), stage, roomy, Modifier.risen(2))
    FlowRow(Modifier.risen(3).padding(top = 36.dp).selectableGroup(), Arrangement.spacedBy(14.dp, Alignment.CenterHorizontally), Arrangement.spacedBy(14.dp)) {
        val grown = maxOf(1f, LocalDensity.current.fontScale * 0.8f)
        for (source in scene.objects("sources")) {
            val chosen = source.getBoolean("chosen")
            val touches = remember { MutableInteractionSource() }
            val shape = RoundedCornerShape(20.dp)
            Column(
                Modifier.width((if (roomy) 112.dp else 96.dp) * grown).heightIn(min = if (roomy) 120.dp else 104.dp).then(if (chosen) Modifier.shade(20.dp, Color(0x265aa8f0), 0.dp, 0.dp, 4.dp) else Modifier)
                    .background(if (chosen) Color(0x1f78b4ff) else stage.glass, shape).border(1.dp, if (chosen) Color(0x99a0cdff) else stage.line, shape).touched(touches, shape)
                    .selectable(chosen, touches, null, role = Role.RadioButton) { doing.run(source) }.padding(horizontal = 4.dp, vertical = 8.dp),
                Arrangement.spacedBy(10.dp, Alignment.CenterVertically),
                Alignment.CenterHorizontally,
            ) {
                Logo(source.getJSONObject("logo"), if (roomy) 56.dp else 44.dp)
                Told(source.getString("label"), 12.5f, if (chosen) stage.text else stage.muted, align = TextAlign.Center)
            }
        }
    }
    Main(scene.getJSONObject("primary"), stage, doing, Modifier.risen(4).padding(top = 34.dp))
    Quiet(scene.getJSONObject("secondary"), stage, doing, 13f, Modifier.risen(5).padding(top = 14.dp))
    setup.words("error")?.let { Error(it) }
}

@Composable
private fun Looks(core: Core, setup: JSONObject, scene: JSONObject, stage: Stage, roomy: Boolean, doing: Doing) {
    Title(scene.getString("title"), stage, roomy, Modifier.risen(1))
    Said(scene.getString("text"), stage, roomy, Modifier.risen(2))
    Row(Modifier.risen(3).padding(top = 34.dp).widthIn(max = 900.dp).fillMaxWidth().selectableGroup(), Arrangement.spacedBy(if (roomy) 18.dp else 10.dp, Alignment.CenterHorizontally)) {
        for ((ix, look) in scene.objects("looks").withIndex()) {
            val chosen = look.getBoolean("chosen")
            val own = remember(look) { Stage(look.getJSONObject("colors")) }
            val touches = remember { MutableInteractionSource() }
            val shape = RoundedCornerShape(16.dp)
            Column(
                Modifier.weight(1f, fill = !roomy).then(if (roomy) Modifier.width(280.dp) else Modifier).touched(touches, shape).selectable(chosen, touches, null, role = Role.RadioButton) { doing.run(look) },
                horizontalAlignment = Alignment.CenterHorizontally,
            ) {
                val lit = if (chosen) Modifier.shade(16.dp, Color(0x405aa8f0), 0.dp, 0.dp, 6.dp).shade(16.dp, Color(0xd9ffffff), 0.dp, 0.dp, 2.dp) else Modifier.shade(16.dp, Color(0xb3000000), 24.dp, 50.dp, (-26).dp)
                Preview(core, ix, own, Modifier.fillMaxWidth().height(if (roomy) 176.dp else 96.dp).then(lit).clip(shape).border(1.dp, stage.line, shape))
                Told(look.getString("label"), 13f, if (chosen) stage.text else stage.muted, Modifier.padding(top = 12.dp), FontWeight.Medium, TextAlign.Center)
            }
        }
    }
    scene.optJSONArray("tabs")?.let { Segments(it.objects(), stage, doing, Modifier.risen(4)) }
    Main(scene.getJSONObject("primary"), stage, doing, Modifier.risen(5).padding(top = 34.dp))
    setup.words("error")?.let { Error(it) }
}

/** Choices on one strip of glass, the chosen one lit. */
@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun Segments(options: List<JSONObject>, stage: Stage, doing: Doing, modifier: Modifier = Modifier) {
    val shape = RoundedCornerShape(12.dp)
    FlowRow(
        modifier.padding(top = 22.dp).shade(12.dp, Color(0x99000000), 20.dp, 40.dp, (-24).dp).background(stage.glass, shape).border(1.dp, stage.line, shape).padding(3.dp).selectableGroup(),
        Arrangement.spacedBy(2.dp),
        Arrangement.spacedBy(2.dp),
    ) {
        for (option in options) {
            val chosen = option.getBoolean("chosen")
            val touches = remember { MutableInteractionSource() }
            Box(
                Modifier.heightIn(min = TOUCH).background(if (chosen) Color(0x24ffffff) else Color.Transparent, RoundedCornerShape(9.dp)).touched(touches, RoundedCornerShape(9.dp))
                    .selectable(chosen, touches, null, role = Role.RadioButton) { doing.run(option) }.padding(horizontal = 16.dp),
                Alignment.Center,
            ) { Told(option.getString("label"), 12.5f, if (chosen) stage.text else stage.muted, weight = FontWeight.Medium, align = TextAlign.Center) }
        }
    }
}

private const val DESIGN_WIDE = 1120
private const val DESIGN_HIGH = 700

/** Trackers fly at a page of Tarn's own and break on it while its advertisements go. */
@Composable
private fun BoxScope.Shield(setup: JSONObject, scene: JSONObject, stage: Stage, wide: Dp, high: Dp, roomy: Boolean, doing: Doing) {
    val sample = scene.getJSONObject("sample")
    val still = LocalLook.current.still
    var started by remember { mutableStateOf(still) }
    val opening = remember { Animatable(if (still) 1f else 0f) }
    val gone = remember { sample.objects("blocks").filter { it.getString("kind") == "blocked" }.map { Animatable(if (still) 1f else 0f) } }
    val stopped = sample.getInt("stopped").toFloat()
    val count = remember { Animatable(if (still) stopped else 0f) }
    LaunchedEffect(Unit) {
        if (still) return@LaunchedEffect
        launch { opening.animateTo(1f, tween(1400, 300, EASE_OUT)) }
        gone.forEachIndexed { ix, block -> launch { block.animateTo(1f, tween(700, 1400 + 350 * ix, SPRING)) } }
        delay(900)
        started = true
    }
    LaunchedEffect(started, stopped) { if (started) if (still) count.snapTo(stopped) else count.animateTo(stopped, tween(1100, easing = SPRING)) }
    val art: @Composable BoxScope.(Dp, Dp, Float) -> Unit = { left, top, scale -> Sample(sample, left, top, scale, { opening.value }, { gone[it].value }, if (started) sample.getInt("streaks") else 0) }
    val scale = minOf(wide / DESIGN_WIDE.dp, high / DESIGN_HIGH.dp).coerceIn(0.5f, 1.25f)
    val aside = 560.dp * scale >= 100.dp * scale + 420.dp
    if (aside) {
        val (left, top) = (wide - DESIGN_WIDE.dp * scale) / 2 to (high - DESIGN_HIGH.dp * scale) / 2
        art(left + 560.dp * scale, top + 130.dp * scale, scale)
        Column(Modifier.padding(start = left + 100.dp * scale).width(420.dp).verticalScroll(rememberScrollState()).heightIn(min = high), Arrangement.Center) {
            ShieldWords(setup, scene, sample, stage, count.value, true, true, doing)
        }
    } else Scene(high, false) {
        ShieldWords(setup, scene, sample, stage, count.value, roomy, false, doing)
        Box(Modifier.padding(top = 24.dp).widthIn(max = PAGE_WIDE).fillMaxWidth().height(330.dp)) { art(48.dp, 10.dp, ((wide - 72.dp) / PAGE_WIDE).coerceIn(0.4f, 0.8f)) }
    }
}

@Composable
private fun ColumnScope.ShieldWords(setup: JSONObject, scene: JSONObject, sample: JSONObject, stage: Stage, count: Float, roomy: Boolean, aside: Boolean, doing: Doing) {
    val align = if (aside) TextAlign.Start else TextAlign.Center
    Title(scene.getString("title"), stage, roomy, Modifier.risen(1), align)
    Said(scene.getString("text"), stage, roomy, Modifier.risen(2).widthIn(max = 380.dp), align)
    Row(Modifier.risen(3).padding(top = 28.dp).semantics(true) { contentDescription = sample.getString("spoken") }, Arrangement.spacedBy(12.dp), Alignment.Bottom) {
        Told(Math.round(count).toString(), 64f, stage.text, Modifier.clearAndSetSemantics {}, HEAVY)
        Told(sample.getString("label"), 14f, stage.muted, Modifier.widthIn(max = if (aside) 120.dp else 160.dp).padding(bottom = 8.dp).clearAndSetSemantics {})
    }
    Segments(scene.objects("levels"), stage, doing, Modifier.risen(4))
    Told(scene.getString("note"), 12.5f, stage.muted, Modifier.risen(4).padding(top = 10.dp).heightIn(min = 18.dp).semantics { liveRegion = LiveRegionMode.Polite }, align = align)
    Main(scene.getJSONObject("primary"), stage, doing, Modifier.risen(5).padding(top = 34.dp))
    setup.words("error")?.let { Error(it) }
}

@Composable
private fun Card(setup: JSONObject, scene: JSONObject, stage: Stage, wide: Dp, roomy: Boolean, doing: Doing) {
    Title(scene.getString("title"), stage, roomy, Modifier.risen(1).widthIn(max = 640.dp))
    scene.optJSONObject("card")?.let {
        val scale = if (roomy) 1.1f else ((wide - 64.dp) / 360.dp).coerceIn(0.5f, 1.1f)
        Box(Modifier.risen(2).padding(top = 34.dp).padding(16.dp)) { ShieldCard(it.getJSONObject("faces"), Modifier.width(360.dp * scale), arrives = true) }
    }
    scene.words("note")?.let { Told(it, 12f, stage.muted, Modifier.risen(3).padding(top = 22.dp), align = TextAlign.Center) }
    Main(scene.getJSONObject("primary"), stage, doing, Modifier.risen(4).padding(top = 34.dp))
    Quiet(scene.getJSONObject("secondary"), stage, doing, 13f, Modifier.risen(5).padding(top = 14.dp))
    setup.words("error")?.let { Error(it) }
}

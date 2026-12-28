// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

package dev.tarn.android.screens

import android.graphics.BlurMaskFilter
import android.graphics.Paint
import android.graphics.Typeface
import androidx.compose.animation.core.CubicBezierEasing
import androidx.compose.animation.core.EaseInOut
import androidx.compose.animation.core.RepeatMode
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.tween
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.absoluteOffset
import androidx.compose.foundation.layout.absolutePadding
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.requiredSize
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.wrapContentSize
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicText
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.State
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.AbsoluteAlignment
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawWithCache
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.RoundRect
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.ClipOp
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.CompositingStrategy
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.TransformOrigin
import androidx.compose.ui.graphics.asAndroidPath
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.graphics.drawscope.clipPath
import androidx.compose.ui.graphics.drawscope.drawIntoCanvas
import androidx.compose.ui.graphics.drawscope.scale
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.nativeCanvas
import androidx.compose.ui.graphics.toArgb
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import dev.tarn.android.Browser
import dev.tarn.android.settings.CLOSE
import dev.tarn.android.settings.LocalLook
import dev.tarn.android.settings.objects
import dev.tarn.android.settings.perspective
import dev.tarn.android.shell.Core
import kotlin.math.hypot
import kotlin.random.Random
import org.json.JSONArray
import org.json.JSONObject

internal val EASE_OUT = CubicBezierEasing(0f, 0f, 0.58f, 1f)

/** A CSS box shadow around a box with these [corner]s; like there, none of it lies beneath the box. */
internal fun Modifier.shade(corner: Dp, color: Color, down: Dp, blur: Dp, spread: Dp) = drawWithCache {
    fun box(by: Float, down: Float) = Path().apply {
        val round = CornerRadius((minOf(corner.toPx(), size.minDimension / 2) + by).coerceAtLeast(0f))
        addRoundRect(RoundRect(-by, down - by, size.width + by, size.height + down + by, round))
    }
    val (own, cast) = box(0f, 0f) to box(spread.toPx(), down.toPx())
    val paint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        this.color = color.toArgb()
        if (blur > 0.dp) maskFilter = BlurMaskFilter(maxOf((blur.toPx() / 2 - 0.5f) / 0.57735f, 0.1f), BlurMaskFilter.Blur.NORMAL)
    }
    onDrawBehind { clipPath(own, ClipOp.Difference) { drawIntoCanvas { it.nativeCanvas.drawPath(cast.asAndroidPath(), paint) } } }
}

/** Text of a drawing, whose size does not follow the user's text size. */
@Composable
internal fun Drawn(text: String, size: Dp, color: Color, modifier: Modifier = Modifier, weight: FontWeight = FontWeight.Normal, family: FontFamily? = null, lines: Int = Int.MAX_VALUE) {
    val points = with(LocalDensity.current) { size.toSp() }
    BasicText(text, modifier, TextStyle(color, points, weight, fontFamily = family, lineHeight = points * CLOSE), maxLines = lines, overflow = TextOverflow.Ellipsis)
}

private class Star(val x: Float, val y: Float, val radius: Float, val alpha: Float)

private val STARS = Random(7).let { of -> List(140) { Star(of.nextFloat(), of.nextFloat() * 0.8f, if (of.nextFloat() < 0.9f) 0.5f + of.nextFloat() * 0.6f else 1.2f, 0.15f + of.nextFloat() * 0.6f) } }
private val STARLIGHT = Color(0xffdcecff)
private const val HALO = 0.2f

private class Lamp(val left: Float, val top: Float, val wide: Float, val high: Float, val seconds: Int, val back: Boolean, val drift: Triple<Float, Float, Float>)

private val LAMPS = listOf(
    Lamp(-0.107f, -0.229f, 0.554f, 0.6f, 22, false, Triple(120f, 60f, 1.1f)),
    Lamp(0.705f, 0.171f, 0.464f, 0.543f, 26, false, Triple(-100f, -40f, 0.92f)),
    Lamp(0.179f, 0.743f, 0.625f, 0.429f, 30, true, Triple(120f, 60f, 1.1f)),
)

/** The stage of a look: its gradient, three soft lights drifting, stars where it has them and a vignette. */
@Composable
internal fun Atmosphere(stage: Stage) = Box(Modifier.fillMaxSize().clearAndSetSemantics {}) {
    val still = LocalLook.current.still
    val drifting = rememberInfiniteTransition("stage")
    Canvas(Modifier.fillMaxSize()) { drawRect(Brush.verticalGradient(listOf(stage.stage.first, stage.stage.second))) }
    for ((ix, lamp) in LAMPS.withIndex()) {
        val (from, to) = if (lamp.back) 1f to 0f else 0f to 1f
        val gone: State<Float>? = if (still) null else drifting.animateFloat(from, to, infiniteRepeatable(tween(lamp.seconds * 1000, easing = EaseInOut), RepeatMode.Reverse), "lamp $ix")
        val color = stage.lamps[ix]
        Canvas(Modifier.fillMaxSize().graphicsLayer {
            val at = gone?.value ?: 0f
            val (x, y, grown) = lamp.drift
            translationX = at * x.dp.toPx()
            translationY = at * y.dp.toPx()
            scaleX = 1f + at * (grown - 1f)
            scaleY = scaleX
            transformOrigin = TransformOrigin(lamp.left + lamp.wide / 2, lamp.top + lamp.high / 2)
            alpha = stage.lights[ix]
            compositingStrategy = CompositingStrategy.ModulateAlpha
        }) { glow(color, lamp) }
    }
    if (stage.stars) Canvas(Modifier.fillMaxSize()) {
        for (star in STARS) drawCircle(STARLIGHT, star.radius.dp.toPx(), Offset(star.x * size.width, star.y * size.height), star.alpha * 0.7f)
    }
    Canvas(Modifier.fillMaxSize()) { ellipse(Offset(size.width / 2, size.height / 2), size, 0.55f to stage.vignette.copy(alpha = 0f), 1f to stage.vignette) }
}

private fun DrawScope.glow(color: Color, lamp: Lamp) {
    val box = Size(size.width * lamp.wide * (1 + 2 * HALO), size.height * lamp.high * (1 + 2 * HALO))
    ellipse(Offset(size.width * (lamp.left + lamp.wide / 2), size.height * (lamp.top + lamp.high / 2)), box, 0.36f to color, 0.68f to color.copy(alpha = 0f))
}

/** A radial gradient filling [box] around [at], whose end lies on the box's corners. */
internal fun DrawScope.ellipse(at: Offset, box: Size, vararg stops: Pair<Float, Color>) {
    if (box.minDimension <= 0f) return
    val radius = hypot(box.width, box.width) / 2
    scale(1f, box.height / box.width, at) {
        drawRect(Brush.radialGradient(*stops, center = at, radius = radius), Offset(at.x - box.width / 2, at.y - box.width / 2), Size(box.width, box.width))
    }
}

private const val COLUMNS = 70

/** A look's own small window: its lake, a sidebar with the window's lights and an address bar. */
@Composable
internal fun Preview(core: Core, ix: Int, stage: Stage, modifier: Modifier) = BoxWithConstraints(modifier.background(Brush.verticalGradient(listOf(stage.window.first, stage.window.second))).clearAndSetSemantics {}) {
    val density = LocalDensity.current.density
    val (wide, high) = maxWidth to maxHeight
    val letters = remember { Paint(Paint.ANTI_ALIAS_FLAG).apply { typeface = Typeface.MONOSPACE } }
    val lines = remember(wide, high) { (core.call("setup", "act" to "preview", "ix" to ix, "width" to wide.value, "height" to high.value, "columns" to COLUMNS) as? JSONArray).objects() }
    Canvas(Modifier.fillMaxSize()) {
        val column = size.width / density / COLUMNS
        scale(density, pivot = Offset.Zero) {
            drawIntoCanvas {
                for (line in lines) {
                    letters.textSize = line.share("size")
                    letters.textScaleX = 1f
                    letters.textScaleX = column / letters.measureText("~")
                    letters.color = Browser.argb(line.getString("color"))
                    it.nativeCanvas.drawText(line.getString("text"), line.share("x"), line.share("y") - letters.ascent(), letters)
                }
            }
        }
    }
    Row(Modifier.fillMaxHeight().width(wide * 0.22f).background(stage.side).absolutePadding(left = 8.dp, top = 8.dp), Arrangement.spacedBy(3.dp)) {
        repeat(3) { Box(Modifier.requiredSize(5.dp).background(Color.White.copy(alpha = 0.35f), CircleShape)) }
    }
    Box(Modifier.absoluteOffset(wide * 0.22f - 1.dp).size(1.dp, high).background(Color.White.copy(alpha = 0.06f)))
    val bar = RoundedCornerShape(6.dp)
    Box(Modifier.absoluteOffset(wide * 0.34f, high * 0.38f).size(wide * 0.54f, 18.dp).background(stage.side, bar).border(1.dp, Color(0x407f7f7f), bar))
}

internal val PAGE_WIDE = 420.dp
internal val PAGE_HIGH = 400.dp
private val PAPER = Color(0xfffbfaf8)
private val GAP = 20.dp

/** The sample page, tilted, with its glowing edge and the trackers breaking on it; [left], [top] and [scale] are where it sits in the box. */
@Composable
internal fun BoxScope.Sample(sample: JSONObject, left: Dp, top: Dp, scale: Float, risen: () -> Float, gone: (Int) -> Float, burst: Int) {
    Streaks(left - 12.dp * scale, top + GAP * scale, top + (PAGE_HIGH - GAP) * scale, burst)
    val (edge, tall) = 18.dp to (PAGE_HIGH + GAP) * scale
    Canvas(Modifier.absoluteOffset(left - 14.dp * scale - 4.dp, top - 10.dp * scale).size(edge, tall)) {
        ellipse(center, size, 0f to Color(0xcc8cc8ff), 0.7071f to Color(0x008cc8ff))
    }
    Box(
        Modifier.absoluteOffset(left + 19.dp * scale, top + 13.dp * scale).size(400.dp * scale, 380.dp * scale).graphicsLayer { alpha = risen() }
            .shade(14.dp * scale, Color.Black.copy(alpha = 0.8f), 50.dp * scale, 100.dp * scale, (-40).dp * scale),
    )
    Box(Modifier.absoluteOffset(left, top).size(PAGE_WIDE * scale, PAGE_HIGH * scale).wrapContentSize(AbsoluteAlignment.TopLeft, unbounded = true)) {
        Page(
            sample,
            gone,
            Modifier.requiredSize(PAGE_WIDE, PAGE_HIGH).graphicsLayer {
                scaleX = scale
                scaleY = scale
                transformOrigin = TransformOrigin(0f, 0f)
            }.graphicsLayer {
                alpha = risen()
                rotationY = -14f + 5f * risen()
                rotationX = 2f
                cameraDistance = perspective(1400f)
            },
        )
    }
}

@Composable
private fun Page(sample: JSONObject, gone: (Int) -> Float, modifier: Modifier) = Column(modifier.clip(RoundedCornerShape(14.dp)).background(PAPER)) {
    val pale = Color(0xffe3e1dd)
    Row(Modifier.fillMaxWidth().height(33.dp).padding(horizontal = 12.dp), Arrangement.spacedBy(6.dp), Alignment.CenterVertically) {
        repeat(3) { Box(Modifier.size(7.dp).background(pale, CircleShape)) }
        Drawn(sample.getString("host"), 11.dp, Color(0xff8a93a0), Modifier.padding(start = 10.dp).background(Color(0xfff1efeb), RoundedCornerShape(6.dp)).padding(horizontal = 10.dp, vertical = 3.dp))
    }
    Box(Modifier.fillMaxWidth().height(1.dp).background(Color(0xffeeeeee)))
    Column(Modifier.padding(horizontal = 24.dp, vertical = 20.dp)) {
        var blocked = 0
        for (block in sample.objects("blocks")) when (block.getString("kind")) {
            "picture" -> {
                val stops = remember(sample) { sample.objects("picture").map { it.share("at") to shade(it.getString("color")) }.toTypedArray() }
                Box(Modifier.padding(bottom = 14.dp).fillMaxWidth().height(block.points("height")).background(Brush.verticalGradient(*stops), RoundedCornerShape(8.dp)))
            }
            "title" -> Drawn(block.getString("text"), 22.dp, Color(0xff1d2430), Modifier.padding(bottom = 10.dp), FontWeight.Bold, FontFamily.Serif)
            "text" -> Drawn(block.getString("text"), 12.5.dp, Color(0xff4a5260), Modifier.padding(bottom = 9.dp), family = FontFamily.Serif)
            else -> {
                val here = 1f - gone(blocked++)
                if (here > 0f) Box(
                    Modifier.padding(vertical = 12.dp * here).fillMaxWidth().height(block.points("height") * here).graphicsLayer { alpha = here }.background(Color(0xffe9e6e1), RoundedCornerShape(8.dp)),
                    Alignment.Center,
                ) { Drawn(block.getString("text"), 10.dp, Color.Black.copy(alpha = 0.35f), weight = FontWeight.SemiBold, lines = 1) }
            }
        }
    }
}

private class Spark(var x: Float, var y: Float, val right: Float, val down: Float, var life: Float = 1f)

private class Streak(val y: Float, var x: Float, val speed: Float, val length: Float) {
    var life = 1f
    var sparks: List<Spark>? = null
}

/** The trackers in flight, in points. */
private class Flying {
    private val chance = Random(77)
    val live = mutableListOf<Streak>()

    fun add(top: Float, bottom: Float) {
        live += Streak(top + chance.nextFloat() * (bottom - top), -60f - chance.nextFloat() * 200f, 7f + chance.nextFloat() * 7f, 60f + chance.nextFloat() * 90f)
    }

    /** One sixtieth of a second. */
    fun step(edge: Float, top: Float, bottom: Float) {
        if (chance.nextFloat() < 0.08f) add(top, bottom)
        for (streak in live) {
            val sparks = streak.sparks
            if (sparks != null) streak.life -= 0.04f
            else {
                streak.x += streak.speed
                if (streak.x >= edge - 4f) streak.sparks = List(7) { Spark(edge - 4f, streak.y, -chance.nextFloat() * 2.5f, (chance.nextFloat() - 0.5f) * 3f) }
            }
            streak.sparks?.forEach {
                it.x += it.right
                it.y += it.down
                it.life -= 0.035f
            }
        }
        live.removeAll { it.life <= 0f }
    }
}

private const val STEP_NANOS = 16_000_000L

/** Trackers flying at the page and breaking on [edge]; none with reduced motion. */
@Composable
private fun Streaks(edge: Dp, top: Dp, bottom: Dp, burst: Int) {
    if (LocalLook.current.still) return
    val flying = remember { Flying() }
    var frame by remember { mutableLongStateOf(0L) }
    LaunchedEffect(burst) { repeat(burst) { flying.add(top.value, bottom.value) } }
    LaunchedEffect(edge, top, bottom) {
        var next = 0L
        while (true) withFrameNanos { now ->
            if (now - next > 10 * STEP_NANOS) next = now
            while (next <= now) {
                flying.step(edge.value, top.value, bottom.value)
                next += STEP_NANOS
            }
            frame = now
        }
    }
    Canvas(Modifier.fillMaxSize()) {
        frame
        val dot = 1.dp.toPx()
        for (streak in flying.live) {
            if (streak.sparks == null || streak.life > 0.7f) {
                val (from, to) = Offset((streak.x - streak.length) * dot, streak.y * dot) to Offset(streak.x * dot, streak.y * dot)
                val end = minOf(streak.x, edge.value - 4f) * dot
                if (end > 0f) drawLine(Brush.linearGradient(listOf(Color(0x00ff7878), Color(0xd9ffaaa0)), from, to), Offset(maxOf(from.x, 0f), from.y), Offset(end, to.y), 1.4f * dot)
            }
            for (spark in streak.sparks.orEmpty()) if (spark.life > 0f) drawRect(Color(0xffaad7ff), Offset(spark.x * dot, spark.y * dot), Size(1.6f * dot, 1.6f * dot), spark.life)
        }
    }
}

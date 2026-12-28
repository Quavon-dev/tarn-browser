// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

package dev.tarn.android.screens

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.absoluteOffset
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicText
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.drawscope.drawIntoCanvas
import androidx.compose.ui.graphics.drawscope.scale
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.nativeCanvas
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.onClick
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import dev.tarn.android.Browser
import dev.tarn.android.R
import dev.tarn.android.glass.rounded
import dev.tarn.android.phone.LocalPictures
import dev.tarn.android.phone.Painter
import dev.tarn.android.phone.Pictures
import dev.tarn.android.phone.part
import dev.tarn.android.settings.Glyph
import dev.tarn.android.settings.LocalLook
import dev.tarn.android.settings.Look
import dev.tarn.android.settings.Words
import dev.tarn.android.settings.color
import dev.tarn.android.settings.words
import dev.tarn.android.shell.Core
import org.json.JSONObject

internal fun shade(hex: String) = Color(Browser.argb(hex))

internal fun JSONObject.points(name: String) = getDouble(name).toFloat().dp

internal fun JSONObject.share(name: String) = getDouble(name).toFloat()

/** The first-run setup, as the core leads through it: the glide of the first launch, the tour and then, if wanted, every detail. */
@Composable
internal fun Setup(core: Core) {
    val now by core.part("setup")
    var last by remember { mutableStateOf<JSONObject?>(null) }
    if (now.has("close")) last = now
    val setup = last ?: return
    val scene = setup.optJSONObject("scene")
    val step = setup.optJSONObject("step")
    val doing = remember(core) { Doing(core) {} }
    val theme by core.part("theme")
    val pictures = remember(core) { Pictures(core) }
    CompositionLocalProvider(LocalLook provides remember(theme) { Look(theme) }, LocalPictures provides pictures) {
        Box(Modifier.fillMaxSize()) {
            when {
                scene != null -> Tour(core, setup, scene, doing)
                step != null -> Ground(core, step.getString("title"), doing, Dp.Infinity) { Steps(core, setup, step, doing) }
            }
            setup.optJSONObject("intro")?.let { Intro(core, it) }
        }
    }
}

/** The mark flying over the lake. A tap ends it, and with reduced motion it is over at once. */
@Composable
private fun Intro(core: Core, intro: JSONObject) {
    val still = LocalLook.current.still
    val done = { core.call(intro.getJSONObject("done")).let {} }
    val density = LocalDensity.current.density
    val painter = remember { Painter() }
    var seconds by remember { mutableFloatStateOf(0f) }
    LaunchedEffect(Unit) {
        val whole = intro.share("seconds")
        var from = 0L
        while (!still && seconds < whole) withFrameNanos {
            if (from == 0L) from = it
            seconds = (it - from) / 1e9f
        }
        done()
    }
    if (still) return
    BoxWithConstraints(Modifier.fillMaxSize().pointerInput(Unit) { detectTapGestures { done() } }.semantics(true) {
        contentDescription = intro.getString("spoken")
        onClick(intro.getString("label")) { done(); true }
    }) {
        val (wide, high) = maxWidth.value to maxHeight.value
        val at = core.call("setup", "act" to "introAt", "width" to wide, "height" to high, "seconds" to seconds) as? JSONObject ?: return@BoxWithConstraints
        Box(Modifier.fillMaxSize().graphicsLayer { alpha = at.share("veil") }.clearAndSetSemantics {}) {
            Canvas(Modifier.fillMaxSize()) {
                val frame = core.frame(wide, high, seconds, null, false)
                scale(density, pivot = Offset.Zero) { drawIntoCanvas { painter.draw(it.nativeCanvas, frame, android.graphics.Color.BLACK) } }
            }
            Mark(at.getJSONObject("icon"))
            Line(intro.getString("name"), at.getJSONObject("name"), shade(intro.getString("nameColor")), FontWeight.Bold)
            Line(intro.getString("tagline"), at.getJSONObject("tagline"), shade(intro.getString("taglineColor")))
            Words(intro.getString("hint"), 12f, shade(intro.getString("hintColor")).copy(alpha = at.share("hint")), Modifier.align(Alignment.BottomCenter).padding(bottom = 24.dp))
        }
    }
}

/** Tarn's icon where the glide lands. */
@Composable
internal fun Mark(icon: JSONObject) = Icon(icon.points("size"), Modifier.absoluteOffset(icon.points("x"), icon.points("y")).graphicsLayer { alpha = icon.share("opacity") })

@Composable
internal fun Icon(size: Dp, modifier: Modifier = Modifier) {
    Box(modifier.size(size).clip(RoundedCornerShape(size * 0.225f))) {
        // The system shows only the inner two thirds of an adaptive icon.
        Image(painterResource(R.drawable.ic_launcher_art), null, Modifier.fillMaxSize().graphicsLayer(scaleX = 1.5f, scaleY = 1.5f), contentScale = ContentScale.Crop)
    }
}

/** A centred line at the height and in the size the glide gives it, whatever the user's text size. */
@Composable
internal fun Line(text: String, at: JSONObject, color: Color, weight: FontWeight = FontWeight.Normal) {
    val size = with(LocalDensity.current) { at.points("size").toSp() }
    BasicText(text, Modifier.fillMaxWidth().offset(y = at.points("top")), TextStyle(color.copy(alpha = color.alpha * at.share("opacity")), size, weight, textAlign = TextAlign.Center))
}

@Composable
internal fun Error(text: String) {
    val look = LocalLook.current
    Words(text, 14.5f, look.warning, Modifier.padding(top = 12.dp).background(look.sheet, rounded(12.dp)).padding(horizontal = 14.dp, vertical = 10.dp).semantics { liveRegion = LiveRegionMode.Polite })
}

/** A site's or an app's logo: its icon, its brand's glyph or its letter. */
@Composable
internal fun Logo(logo: JSONObject, size: Dp) {
    val icon = LocalPictures.current.named(logo.words("icon"))
    val brand = logo.words("brand")
    if (icon != null) return Image(icon, null, Modifier.size(size).clip(RoundedCornerShape(size * 0.22f)), contentScale = ContentScale.Crop)
    Box(Modifier.size(size).background(logo.color("color")!!, RoundedCornerShape(size * 0.28f)).clearAndSetSemantics {}, Alignment.Center) {
        if (brand != null) Glyph(brand, size * 0.58f, Color.White)
        else BasicText(logo.getString("letter"), style = TextStyle(Color.White, with(LocalDensity.current) { (size * 0.5f).toSp() }, FontWeight.Bold))
    }
}

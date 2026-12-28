// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

package dev.tarn.android.tablet

import android.content.res.AssetManager
import androidx.compose.animation.core.FiniteAnimationSpec
import androidx.compose.animation.core.snap
import androidx.compose.animation.core.spring
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsHoveredAsState
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.text.BasicText
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.BlendMode
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.CompositingStrategy
import androidx.compose.ui.graphics.Shadow
import androidx.compose.ui.graphics.compositeOver
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.luminance
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.disabled
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.ResolvedTextDirection
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.tarn.android.cards.Glyph
import dev.tarn.android.glass.Finish
import dev.tarn.android.glass.Glass
import dev.tarn.android.glass.glass
import dev.tarn.android.glass.rounded
import dev.tarn.android.phone.Label
import dev.tarn.android.phone.Look
import dev.tarn.android.phone.TOUCH
import dev.tarn.android.phone.control
import dev.tarn.android.phone.edged
import dev.tarn.android.phone.raised
import dev.tarn.android.shell.PageStage

internal fun <T> glide(still: Boolean): FiniteAnimationSpec<T> = if (still) snap() else spring(dampingRatio = 0.86f, stiffness = 420f)

/** A name on one line that fades out where it does not fit. */
@Composable
internal fun Name(text: String, size: Float, color: Color, modifier: Modifier = Modifier, strong: Boolean = false, shadow: Shadow? = null, family: FontFamily? = Finish.family) {
    var cut by remember { mutableStateOf(false) }
    var leads by remember { mutableStateOf(true) }
    val fades = if (!cut) Modifier else Modifier.graphicsLayer { compositingStrategy = CompositingStrategy.Offscreen }.drawWithContent {
        drawContent()
        val fade = 28.dp.toPx().coerceAtMost(this.size.width)
        val from = if (!leads) fade else this.size.width - fade
        val to = if (!leads) 0f else this.size.width
        val left = minOf(from, to)
        drawRect(Brush.horizontalGradient(listOf(Color.Black, Color.Transparent).let { if (leads) it else it.reversed() }, left, left + fade), Offset(left, 0f), Size(fade, this.size.height), blendMode = BlendMode.DstIn)
    }
    BasicText(
        text,
        modifier.then(fades),
        TextStyle(color, size.sp, if (strong) FontWeight.SemiBold else FontWeight.Normal, fontFamily = family, shadow = shadow),
        softWrap = false,
        maxLines = 1,
        overflow = TextOverflow.Clip,
        onTextLayout = {
            cut = it.hasVisualOverflow
            leads = it.getParagraphDirection(0) == ResolvedTextDirection.Ltr
        },
    )
}

/** The rim of what lies on the sidebar's glass. White does not show on a white page, so a dark line joins it there. */
internal fun Modifier.rimmed(state: TabletState, corner: Dp) = state.phone.look.let { look ->
    val pale = look.light && (state.phone.ground ?: look.page).luminance() > PALE
    edged(look, corner).then(if (pale) Modifier.border(1.dp, look.text.copy(alpha = 0.1f), rounded(corner)) else Modifier)
}

internal val LocalStage = staticCompositionLocalOf<PageStage> { error("no stage") }

/** What lies raised on the glass of the sidebar and the toolbar: the selected tab and the address. Clear glass shows the page nearly sharp, so there it is blurred once more. */
@Composable
internal fun Modifier.raised(state: TabletState, corner: Dp): Modifier {
    val look = state.phone.look
    if (look.bar.alpha == 1f) return raised(look, look.raised, corner)
    val fill = if (!Finish.clear) Modifier.background(look.lifted, rounded(corner)) else {
        val frosted = Glass.bar(look.lifted.compositeOver(look.bar), look.light).copy(edge = Color.Transparent, shine = Color.Transparent, shadow = Color.Transparent, frosted = true)
        Modifier.glass(LocalStage.current, frosted, corner)
    }
    return then(fill).rimmed(state, corner)
}

/** A round button of 48 dp around [glyph]. */
@Composable
internal fun Tool(glyph: String, name: String, look: Look, modifier: Modifier = Modifier, on: Boolean = true, ink: Color = look.text, trail: (() -> Unit)? = null, tall: Dp = TOUCH, mark: (@Composable () -> Unit)? = null, press: () -> Unit) {
    val touch = modifier.size(TOUCH, tall).then(if (on && trail != null) Modifier.other(trail) else Modifier)
    val layout = LocalLayoutDirection.current
    Box(if (on) touch.control(look, 24.dp, name, trail, trail?.let { "Page History" }, press) else touch.alpha(0.35f).semantics { contentDescription = name; disabled() }, Alignment.Center) {
        if (mark != null) mark() else Box(Modifier.graphicsLayer { if (glyph in LEANING && layout == LayoutDirection.Rtl) scaleX = -1f }) { Glyph(glyph, 20.dp, ink) }
    }
}

private const val PALE = 0.85f
private val LEANING = setOf("back", "forward", "sidebar")

private val drawn = HashSet<String>()

private fun known(assets: AssetManager, name: String): Boolean {
    if (drawn.isEmpty()) assets.list("")?.forEach { file -> if (file.endsWith(".svg")) drawn += file.removeSuffix(".svg") }
    return name in drawn
}

/** The icon chosen for a folder or group: one of Tarn's outlines or a character. */
@Composable
internal fun Sign(icon: String, otherwise: String, size: Dp, color: Color) {
    val assets = LocalContext.current.assets
    when {
        icon.isEmpty() -> Glyph(otherwise, size, color)
        known(assets, icon) -> Glyph(icon, size, color)
        else -> Label(icon, size.value * 0.8f, color)
    }
}

@Composable
internal fun hovered(source: MutableInteractionSource): Boolean = source.collectIsHoveredAsState().value

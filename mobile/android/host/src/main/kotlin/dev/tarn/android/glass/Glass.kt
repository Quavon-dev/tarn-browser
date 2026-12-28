// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

package dev.tarn.android.glass

import android.annotation.TargetApi
import android.graphics.BlurMaskFilter
import android.graphics.ColorMatrix
import android.graphics.ColorMatrixColorFilter
import android.graphics.Paint
import android.graphics.RenderEffect
import android.graphics.RenderNode
import android.graphics.Shader
import android.os.Build
import android.view.ViewTreeObserver
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.CacheDrawScope
import androidx.compose.ui.draw.DrawResult
import androidx.compose.ui.draw.drawWithCache
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.RoundRect
import androidx.compose.ui.graphics.ClipOp
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.PathOperation
import androidx.compose.ui.graphics.asAndroidPath
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.drawscope.clipPath
import androidx.compose.ui.graphics.drawscope.drawIntoCanvas
import androidx.compose.ui.graphics.drawscope.translate
import androidx.compose.ui.graphics.nativeCanvas
import androidx.compose.ui.graphics.toArgb
import androidx.compose.ui.layout.LayoutCoordinates
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.layout.positionInWindow
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import dev.tarn.android.shell.PageStage

/** A surface over the page. The alpha of [fill] is how much of the page it hides, opaque for a solid one. What is [frosted] blurs it however clear the user wants glass. */
data class Glass(
    val fill: Color,
    val edge: Color,
    val shine: Color,
    val shadow: Color,
    val blur: Dp,
    val saturation: Float,
    val drop: Dp,
    val spread: Dp,
    val frosted: Boolean = false,
) {
    /** The same surface where nothing can be blurred. */
    fun solid() = copy(fill = fill.copy(alpha = 1f), shine = Color.Transparent)

    /** The same surface on the start page, whose backdrop runs up to its edge. */
    fun flat(light: Boolean) = copy(shadow = Color.Transparent, edge = if (light) LINE else edge)

    companion object {
        private val LINE = Color.Black.copy(alpha = 0.1f)

        fun bar(fill: Color, light: Boolean) = of(fill, light, 0xc4, 0x33, 0xd0, 0x2b, if (light) Color(0x2b000000) else Color(0x77000000), 14.dp, 1.7f, 8.dp, 24.dp)

        fun card(fill: Color, light: Boolean) = of(fill, light, 0xd0, 0x3d, 0xff, 0x47, if (light) Color(0x470a1930) else Color(0x88000000), 30.dp, 1.8f, (-10).dp, 44.dp).copy(frosted = true)

        private fun of(fill: Color, light: Boolean, edge: Int, darkEdge: Int, shine: Int, darkShine: Int, shadow: Color, blur: Dp, saturation: Float, drop: Dp, spread: Dp): Glass {
            fun white(alpha: Int) = Color.White.copy(alpha = alpha / 255f)
            val clear = fill.alpha < 1f
            val rim = if (light && !clear) LINE else white(if (light) edge else darkEdge)
            return Glass(fill, rim, if (clear) white(if (light) shine else darkShine) else Color.Transparent, shadow, blur, saturation, drop, spread)
        }
    }
}

/** The stage behind a glass, blurred. It ends where the stage ends: past its edge there is nothing, and the blur would let the sharp page through. */
@TargetApi(31)
private class Behind(private val stage: PageStage, sigma: Float, saturation: Float) : ViewTreeObserver.OnPreDrawListener {
    val node = RenderNode("glass")
    var at: LayoutCoordinates? = null
    private val pad = (sigma * 2.5f).toInt()
    private val stageAt = IntArray(2)
    private var drawn: List<Any>? = null

    init {
        val radius = maxOf((sigma - 0.5f) / 0.57735f, 0.1f)
        val blur = RenderEffect.createBlurEffect(radius, radius, Shader.TileMode.CLAMP)
        node.setRenderEffect(RenderEffect.createColorFilterEffect(ColorMatrixColorFilter(ColorMatrix().apply { setSaturation(saturation) }), blur))
    }

    override fun onPreDraw(): Boolean {
        follow()
        return true
    }

    /** Before each frame, and once more where Compose lays out only as it draws, which would leave the blur a frame behind. */
    fun follow() {
        val at = at?.takeIf { it.isAttached && it.size.width > 0 && it.size.height > 0 } ?: return
        val picture = stage.node ?: return
        val place = at.positionInWindow()
        stage.getLocationInWindow(stageAt)
        val x = stageAt[0] - place.x.toInt()
        val y = stageAt[1] - place.y.toInt()
        val now = listOf(x, y, at.size, stage.width, stage.height, picture)
        if (now == drawn && node.hasDisplayList()) return
        drawn = now
        node.setPosition(maxOf(-pad, x), maxOf(-pad, y), minOf(at.size.width + pad, x + stage.width), minOf(at.size.height + pad, y + stage.height))
        if (node.width <= 0 || node.height <= 0) return
        val canvas = node.beginRecording()
        try {
            canvas.translate((x - node.left).toFloat(), (y - node.top).toFloat())
            canvas.drawRenderNode(picture)
        } finally {
            node.endRecording()
        }
    }
}

/** Draws [glass] behind the content, with what [stage] shows there blurred. Where nothing can be blurred it is solid. */
@Composable
fun Modifier.glass(stage: PageStage, glass: Glass, corner: Dp): Modifier {
    val density = LocalDensity.current.density
    val blurs = glass.fill.alpha < 1f && Build.VERSION.SDK_INT >= 31
    val blur = if (Finish.clear && !glass.frosted) glass.blur * CLEAR else glass.blur
    val behind = remember(stage, blurs, blur, glass.saturation, density) {
        if (blurs) Behind(stage, blur.value * density, glass.saturation) else null
    }
    DisposableEffect(behind) {
        val observer = stage.viewTreeObserver
        behind?.let(observer::addOnPreDrawListener)
        onDispose { behind?.let((if (observer.isAlive) observer else stage.viewTreeObserver)::removeOnPreDrawListener) }
    }
    val shown = if (blurs) glass else glass.solid()
    return onGloballyPositioned {
        behind?.at = it
        behind?.follow()
    }.drawWithCache { surface(shown, corner, behind) }
}

private const val CLEAR = 0.18f

/** The opaque surface security information lies on. */
fun Modifier.solid(glass: Glass, corner: Dp) = drawWithCache { surface(glass.solid(), corner, null) }

private fun CacheDrawScope.surface(glass: Glass, corner: Dp, behind: Behind?): DrawResult {
    val radius = CornerRadius(minOf(corner.fit().toPx(), size.minDimension / 2))
    fun outline(down: Float) = Path().apply { addRoundRect(RoundRect(0f, down, size.width, size.height + down, radius)) }
    val shape = outline(0f)
    val shine = Path.combine(PathOperation.Difference, shape, outline(1.5.dp.toPx()))
    val shadow = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        color = glass.shadow.toArgb()
        maskFilter = BlurMaskFilter(glass.spread.toPx() / 2, BlurMaskFilter.Blur.NORMAL)
    }
    return onDrawBehind {
        clipPath(shape, ClipOp.Difference) {
            translate(top = glass.drop.toPx()) { drawIntoCanvas { it.nativeCanvas.drawPath(shape.asAndroidPath(), shadow) } }
        }
        clipPath(shape) {
            if (behind != null && Build.VERSION.SDK_INT >= 31) {
                // Where the page ends at the keyboard its blur fades, and the sharp page would show.
                drawRect(glass.fill.copy(alpha = 1f))
                drawIntoCanvas { if (it.nativeCanvas.isHardwareAccelerated) it.nativeCanvas.drawRenderNode(behind.node) }
            }
            drawRect(glass.fill)
            drawPath(shine, glass.shine)
            drawPath(shape, glass.edge, style = Stroke(1.2.dp.toPx()))
        }
    }
}

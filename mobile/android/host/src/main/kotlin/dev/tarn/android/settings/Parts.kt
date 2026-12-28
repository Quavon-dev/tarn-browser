// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

package dev.tarn.android.settings

import android.graphics.Picture
import android.util.LruCache
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsFocusedAsState
import androidx.compose.foundation.interaction.collectIsPressedAsState
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.defaultMinSize
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.sizeIn
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicText
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ColorFilter
import androidx.compose.ui.graphics.Paint
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.graphics.drawscope.drawIntoCanvas
import androidx.compose.ui.graphics.drawscope.scale
import androidx.compose.ui.graphics.nativeCanvas
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.LineBreak
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextDirection
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.tarn.android.Browser
import dev.tarn.android.glass.fit
import dev.tarn.android.glass.rounded
import java.io.IOException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import org.json.JSONArray
import org.json.JSONObject

internal val TOUCH = 48.dp

internal fun JSONObject.words(name: String): String? = if (isNull(name)) null else getString(name)

internal fun JSONObject.color(name: String): Color? = words(name)?.let { Color(Browser.argb(it)) }

internal fun JSONArray?.objects(): List<JSONObject> = if (this == null) emptyList() else List(length(), ::getJSONObject)

internal fun JSONObject.objects(name: String) = optJSONArray(name).objects()

/** The colours the core resolved for a page of controls. */
@Immutable
internal class Look(theme: JSONObject) {
    private val colors = theme.getJSONObject("colors")
    private val secure = theme.getJSONObject("secure")
    val page = of(colors, "page").copy(alpha = 1f)
    val group = of(colors, "group")
    val text = of(colors, "text")
    val muted = of(colors, "muted")
    val hairline = of(colors, "hairline")
    val control = of(colors, "control")
    val selected = of(colors, "selected")
    val pressed = of(colors, "pressed")
    val accent = of(colors, "accent")
    val accentText = of(colors, "accentText")
    val onAccent = of(colors, "onAccent")
    val sheet = of(secure, "surface").copy(alpha = 1f)
    val sheetText = of(secure, "text")
    val sheetMuted = of(secure, "muted")
    val sheetControl = of(secure, "control")
    val warning = of(secure, "warning")
    val danger = of(secure, "danger")
    val raised = of(colors, "raised")
    val sheeted = of(colors, "surface").copy(alpha = 1f)
    val backdrop = theme.getJSONObject("backdrop").let { wash ->
        Brush.linearGradient(listOf(of(wash, "from"), of(wash, "to")))
    }
    val light = theme.getBoolean("light")
    val chosen = if (light) page else of(colors, "surface").copy(alpha = 1f)
    val still = theme.getBoolean("reduceMotion")
    private val radius = theme.getJSONObject("radius")
    val corner = radius.getDouble("card").toFloat().dp
    val inner = radius.getDouble("group").toFloat().dp
    val tile = radius.getDouble("tile").toFloat().dp

    private fun of(part: JSONObject, name: String) = Color(Browser.argb(part.getString(name)))
}

internal val LocalLook = staticCompositionLocalOf<Look> { error("no look") }

/** Text that reads in its own direction and starts where the layout does. */
@Composable
internal fun written(color: Color, size: Float, weight: FontWeight = FontWeight.Normal, align: TextAlign = TextAlign.Start): TextStyle {
    val rtl = LocalLayoutDirection.current == LayoutDirection.Rtl
    val side = if (align == TextAlign.Center) align else if (rtl == (align == TextAlign.End)) TextAlign.Left else TextAlign.Right
    return TextStyle(color, size.sp, weight, textAlign = side, textDirection = TextDirection.Content)
}

/** The line height of the first start's scenes. */
internal const val CLOSE = 1.172f

@Composable
internal fun Words(
    text: String,
    size: Float,
    color: Color,
    modifier: Modifier = Modifier,
    weight: FontWeight = FontWeight.Normal,
    align: TextAlign = TextAlign.Start,
    lines: Int = Int.MAX_VALUE,
    even: Boolean = false,
    lead: Float = 1.35f,
) = BasicText(text, modifier, written(color, size, weight, align).copy(lineHeight = (size * lead).sp, lineBreak = if (even) LineBreak.Heading else LineBreak.Unspecified), maxLines = lines, overflow = TextOverflow.Ellipsis)

@Composable
internal fun Heading(text: String, size: Float, modifier: Modifier = Modifier) =
    Words(text, size, LocalLook.current.text, modifier.semantics { heading() }, if (size > 24f) FontWeight.Bold else FontWeight.SemiBold)

/** The shape of the focus around a row as wide as its group, which has the group's own corners. */
internal val LocalRing = compositionLocalOf<Shape> { ring(0.dp, 0.dp) }

internal fun ring(top: Dp, bottom: Dp): Shape {
    val least = 12.dp.fit()
    val (above, below) = maxOf(top, least) to maxOf(bottom, least)
    return RoundedCornerShape(above, above, below, below)
}

/** Shows a press and, for a keyboard, the focus. */
@Composable
internal fun Modifier.touched(source: MutableInteractionSource, shape: Shape = rounded(12.dp)): Modifier {
    val held by source.collectIsPressedAsState()
    val focused by source.collectIsFocusedAsState()
    val look = LocalLook.current
    return this
        .then(if (focused) Modifier.border(2.dp, look.accentText, shape) else Modifier)
        .then(if (held) Modifier.background(look.pressed, shape) else Modifier)
}

@Composable
internal fun Modifier.pressed(enabled: Boolean = true, shape: Shape = rounded(12.dp), press: () -> Unit): Modifier {
    val source = remember { MutableInteractionSource() }
    return touched(source, shape).clickable(source, null, enabled, role = Role.Button, onClick = press)
}

@Composable
internal fun Push(label: String, modifier: Modifier = Modifier, enabled: Boolean = true, main: Boolean = false, danger: Boolean = false, sheet: Boolean = false, press: () -> Unit) {
    val look = LocalLook.current
    val fill = if (main) look.accent else if (sheet) look.sheetControl else look.control
    val ink = when {
        main -> look.onAccent
        danger -> look.danger
        sheet -> look.sheetText
        else -> look.text
    }
    Box(
        modifier.alpha(if (enabled) 1f else 0.45f).heightIn(min = TOUCH).padding(vertical = 4.dp).clip(rounded(12.dp)).background(if (danger && !sheet) look.sheet else fill).pressed(enabled, press = press)
            .defaultMinSize(minHeight = 40.dp).padding(horizontal = 14.dp, vertical = 8.dp),
        Alignment.Center,
    ) { Words(label, 15f, ink, weight = FontWeight.Medium, align = TextAlign.Center) }
}

@Composable
internal fun Small(glyph: String, label: String, enabled: Boolean = true, ink: Color = LocalLook.current.muted, press: () -> Unit) =
    Box(Modifier.size(TOUCH).semantics { contentDescription = label }.pressed(enabled, CircleShape, press), Alignment.Center) {
        Glyph(glyph, 20.dp, ink)
    }

/** The drawings of `crates/ui/icons`, parsed once each. */
private object Drawn {
    private val kept = LruCache<String, Picture>(128)

    fun known(name: String): Picture? = kept.get(name)

    fun keep(name: String, svg: String) = picture(svg).also { kept.put(name, it) }
}

@Composable
internal fun drawing(key: String, svg: () -> String?): Picture? {
    val shown by produceState(Drawn.known(key), key) {
        value = Drawn.known(key) ?: svg()?.let { withContext(Dispatchers.Default) { Drawn.keep(key, it) } }
    }
    return shown
}

private val DIRECTIONS = setOf("chevron-right", "chevron-left", "back", "forward", "external-link", "undo-2")

@Composable
internal fun Glyph(name: String, size: Dp, color: Color) {
    val assets = LocalContext.current.assets
    val shown = drawing("icon:$name") {
        try {
            assets.open("$name.svg").use { it.readBytes().decodeToString() }
        } catch (_: IOException) {
            null
        }
    }
    val mirrored = name in DIRECTIONS && LocalLayoutDirection.current == LayoutDirection.Rtl
    val tint = remember(color) { Paint().apply { colorFilter = ColorFilter.tint(color) } }
    Canvas(Modifier.size(size).clearAndSetSemantics {}) {
        val picture = shown ?: return@Canvas
        val by = this.size.width / picture.width
        scale(if (mirrored) -1f else 1f, 1f) {
            scale(by, by, Offset.Zero) {
                drawIntoCanvas {
                    it.saveLayer(Rect(Offset.Zero, Size(picture.width.toFloat(), picture.height.toFloat())), tint)
                    it.nativeCanvas.drawPicture(picture)
                    it.restore()
                }
            }
        }
    }
}

/** A glyph on the coloured tile of its section. */
@Composable
internal fun Tile(glyph: String, color: Color) =
    Box(Modifier.sizeIn(30.dp, 30.dp).size(30.dp).background(color, rounded(8.dp)), Alignment.Center) { Glyph(glyph, 18.dp, Color.White) }

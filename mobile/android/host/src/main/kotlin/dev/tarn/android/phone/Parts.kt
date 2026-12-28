// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

package dev.tarn.android.phone

import android.graphics.BitmapFactory
import android.util.LruCache
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsFocusedAsState
import androidx.compose.foundation.interaction.collectIsPressedAsState
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.text.BasicText
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.composed
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.Shadow
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.lerp
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextDirection
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.tarn.android.glass.Finish
import dev.tarn.android.glass.rounded
import dev.tarn.android.shell.Core
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

internal val TOUCH = 48.dp

@Composable
internal fun Label(
    text: String,
    size: Float,
    color: Color,
    modifier: Modifier = Modifier,
    weight: FontWeight = FontWeight.Normal,
    align: TextAlign = TextAlign.Unspecified,
    shadow: Shadow? = null,
    lines: Int = 1,
    direction: TextDirection = TextDirection.Unspecified,
    family: FontFamily? = Finish.family,
) = BasicText(text, modifier, TextStyle(color, size.sp, weight, fontFamily = family, textAlign = align, shadow = shadow, textDirection = direction), maxLines = lines, overflow = TextOverflow.Ellipsis)

/** A site's host. Its end names its owner, so a long one loses its start. */
@Composable
internal fun SiteName(host: String, size: Float, color: Color, modifier: Modifier = Modifier, weight: FontWeight = FontWeight.Normal, family: FontFamily? = null) =
    BasicText(host, modifier, TextStyle(color, size.sp, weight, fontFamily = family, textDirection = TextDirection.Ltr), overflow = TextOverflow.StartEllipsis, softWrap = false, maxLines = 1)

/** What is wrong with a field, on the opaque fill its colour is sure to read on. */
@Composable
internal fun Wrong(text: String, look: Look) =
    Label(
        text,
        13f,
        look.error,
        Modifier.padding(top = 6.dp).background(look.address, rounded(12.dp)).padding(horizontal = 12.dp, vertical = 5.dp).semantics { liveRegion = LiveRegionMode.Polite },
        lines = 3,
    )

/** A control that sinks a little while held and shows its focus for a keyboard. */
internal fun Modifier.control(look: Look, corner: Dp, name: String?, hold: (() -> Unit)? = null, holds: String? = null, press: () -> Unit) = composed {
    val touches = remember { MutableInteractionSource() }
    val held by touches.collectIsPressedAsState()
    val focused by touches.collectIsFocusedAsState()
    val shape = rounded(corner)
    this
        .graphicsLayer {
            val scale = if (held && !look.still) 0.97f else 1f
            scaleX = scale
            scaleY = scale
        }
        .then(if (focused) Modifier.border(2.dp, look.accent, shape) else Modifier)
        .background(if (held) look.pressed else Color.Transparent, shape)
        .then(if (name == null) Modifier else Modifier.semantics { contentDescription = name })
        .then(
            if (hold == null) Modifier.clickable(touches, null, role = Role.Button, onClick = press)
            else Modifier.combinedClickable(touches, null, role = Role.Button, onLongClickLabel = holds, onLongClick = hold, onClick = press)
        )
}

/** The pictures of sites and tabs, kept in memory while the screen lives. */
internal class Pictures(private val core: Core) {
    private val kept = LruCache<String, ImageBitmap>(KEPT)

    @Composable
    fun named(name: String?): ImageBitmap? {
        val shown by produceState(name?.let(kept::get), name) {
            value = name?.let(kept::get)
            if (name == null || value != null) return@produceState
            val png = core.image(name) ?: return@produceState
            value = withContext(Dispatchers.Default) { BitmapFactory.decodeByteArray(png, 0, png.size)?.asImageBitmap() }?.also { kept.put(name, it) }
        }
        return shown
    }

    private companion object {
        const val KEPT = 96
    }
}

internal val LocalPictures = staticCompositionLocalOf<Pictures> { error("no pictures") }

/** A site's icon, its letter tile, or the glyph of a row that is no site. */
@Composable
internal fun SiteIcon(site: Site, size: Dp, corner: Dp, look: Look) {
    val shape = rounded(corner)
    val icon = LocalPictures.current.named(site.icon)
    val letter = initial(site.icon)
    when {
        icon != null -> Image(icon, null, Modifier.size(size).clip(shape), contentScale = ContentScale.Crop)
        letter != null -> Initial(letter, size, shape)
        else -> Box(Modifier.size(size).background(look.field, shape), Alignment.Center) { Icon(Icons.named(site.glyph ?: "globe"), size * 0.58f, look.text) }
    }
}

/** The letter, fill and ink the core names for a site without an icon. */
internal fun initial(icon: String?): Triple<String, Color, Color>? =
    icon?.split(':')?.takeIf { it.size == 4 && it[0] == "letter" }?.let { Triple(it[1], rgba(it[2]), rgba(it[3])) }

@Composable
private fun Initial(tile: Triple<String, Color, Color>, size: Dp, shape: Shape) {
    val (letter, fill, ink) = tile
    val fixed = with(LocalDensity.current) { (size * 0.54f).toSp() }
    Box(Modifier.size(size).background(Brush.verticalGradient(listOf(fill, lerp(fill, Color.Black, 0.14f))), shape), Alignment.Center) {
        BasicText(letter, Modifier.clearAndSetSemantics {}, style = TextStyle(ink, fixed, FontWeight.Bold))
    }
}

internal fun Modifier.edged(look: Look, corner: Dp) = border(0.5.dp, if (look.light) Color.White.copy(alpha = 0.82f) else Color.White.copy(alpha = 0.24f), rounded(corner))

/** What lies raised where nothing is see-through: the tab in front, and the address where it is opaque. */
internal fun Modifier.raised(look: Look, fill: Color, corner: Dp): Modifier {
    val shape = rounded(corner)
    val shade = Color.Black.copy(alpha = if (look.light) 0.35f else 0.6f)
    return shadow(1.5.dp, shape, clip = false, ambientColor = shade, spotColor = shade).background(fill.copy(alpha = 1f), shape).border(0.5.dp, look.edge, shape)
}

internal fun Modifier.edged(color: Color, width: Dp, corner: Dp) = border(width, color, rounded(corner))

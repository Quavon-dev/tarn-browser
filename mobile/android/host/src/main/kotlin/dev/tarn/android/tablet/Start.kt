// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

package dev.tarn.android.tablet

import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.expandHorizontally
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.shrinkHorizontally
import androidx.compose.foundation.background
import androidx.compose.foundation.hoverable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Shadow
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.luminance
import androidx.compose.ui.layout.boundsInRoot
import androidx.compose.ui.layout.layout
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import dev.tarn.android.cards.Glyph
import dev.tarn.android.glass.Glass
import dev.tarn.android.glass.glass
import dev.tarn.android.glass.rounded
import dev.tarn.android.phone.Backdrop
import dev.tarn.android.phone.Ground
import dev.tarn.android.phone.Icon
import dev.tarn.android.phone.Icons
import dev.tarn.android.phone.Label
import dev.tarn.android.phone.Lake
import dev.tarn.android.phone.LocalServers
import dev.tarn.android.phone.Look
import dev.tarn.android.phone.Mark
import dev.tarn.android.phone.Scene
import dev.tarn.android.phone.Site
import dev.tarn.android.phone.SiteIcon
import dev.tarn.android.phone.Start
import dev.tarn.android.phone.TOUCH
import dev.tarn.android.phone.control
import dev.tarn.android.phone.edged
import dev.tarn.android.phone.effect
import dev.tarn.android.phone.part
import dev.tarn.android.shell.Core
import dev.tarn.android.shell.PageStage
import kotlin.math.roundToInt

private const val FIELD_AT = 928f / 1512f
private const val LINKS_AT = 1157f / 1512f
private val LINK = 46.dp

/** Where the start page's field lies in a window of [screen] with its first [beside] pixels taken. */
internal fun Density.field(screen: IntSize, beside: Int, above: Int, mirrored: Boolean): Rect {
    val room = screen.width - beside
    val width = minOf(560.dp.toPx(), room - 48.dp.toPx()).coerceAtLeast(0f)
    val height = 54.dp.toPx() * maxOf(1f, fontScale * 0.85f)
    val left = (if (mirrored) 0 else beside) + (room - width) / 2
    val top = maxOf(above + 12.dp.toPx(), minOf(screen.height * FIELD_AT, screen.height - height - 130.dp.toPx()))
    return Rect(left, top, left + width, top + height)
}

/** The backdrop of a new tab and its quick links, which lie beneath the glass. */
@Composable
internal fun StartPage(core: Core, look: Look, scene: Scene, start: Start, beside: Int, above: Int, hold: (Site, Rect) -> Unit, add: (Rect) -> Unit) {
    val names = remember { mutableFloatStateOf(0f) }
    val mirrored = LocalLayoutDirection.current == LayoutDirection.Rtl
    val hover = remember { MutableInteractionSource() }
    Ground(look)
    if (scene.lake) Lake(core, look, names) else Backdrop(core, look, scene)
    Column(
        Modifier
            .fillMaxSize()
            .layout { inner, limits ->
                val screen = IntSize(limits.maxWidth, limits.maxHeight)
                val field = field(screen, beside, above, mirrored)
                val top = (field.bottom + 14.dp.toPx()).roundToInt()
                val placed = inner.measure(limits.copy(minWidth = 0, maxWidth = screen.width - beside, minHeight = 0, maxHeight = (screen.height - top).coerceAtLeast(0)))
                val wanted = (screen.height * LINKS_AT).roundToInt().coerceAtMost(screen.height - placed.height)
                val at = maxOf(top, wanted)
                names.floatValue = at + LINK.toPx()
                layout(screen.width, screen.height) { placed.place((if (mirrored) 0 else beside) + (screen.width - beside - placed.width) / 2, at) }
            }
            .hoverable(hover)
            .verticalScroll(rememberScrollState())
            .padding(horizontal = 24.dp, vertical = 4.dp),
        Arrangement.spacedBy(16.dp),
        Alignment.CenterHorizontally,
    ) {
        Links(core, start, look, start.editable && (start.tiles.none { it.link != null } || hovered(hover)), hold, add)
        start.mark?.let { Kept(it, look) }
        start.servers?.let { LocalServers(core, it, look) }
    }
}

@Composable
private fun Kept(mark: Mark, look: Look) = Row(
    Modifier.background(look.address, rounded(18.dp)).padding(horizontal = 14.dp, vertical = 9.dp),
    Arrangement.spacedBy(8.dp),
    Alignment.CenterVertically,
) {
    Glyph(mark.glyph, 16.dp, look.addressText)
    Label(mark.note, 13f, look.addressText, weight = FontWeight.Medium, lines = 3, family = null)
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun Links(core: Core, start: Start, look: Look, adds: Boolean, hold: (Site, Rect) -> Unit, add: (Rect) -> Unit) {
    val ink = start.ink
    val halo = if (ink.luminance() > 0.5f) Color.Black.copy(alpha = 0.4f) else Color.White.copy(alpha = 0.8f)
    val density = LocalDensity.current.density
    val shadow = Shadow(halo, Offset(0f, density), 3 * density)
    FlowRow(horizontalArrangement = Arrangement.spacedBy(6.dp, Alignment.CenterHorizontally), verticalArrangement = Arrangement.spacedBy(12.dp)) {
        for (site in start.tiles) {
            var place by remember { mutableStateOf(Rect.Zero) }
            Tile(site.title, ink, shadow, Modifier.other { hold(site, place) }.control(look, 13.dp, null, { hold(site, place) }, "Menu") { core.call(site.command) }) {
                Box(Modifier.onGloballyPositioned { place = it.boundsInRoot() }.shadow(4.dp, rounded(13.dp))) { SiteIcon(site, LINK, 13.dp, look) }
            }
        }
        AnimatedVisibility(adds, enter = fadeIn(glide(look.still)) + expandHorizontally(glide(look.still)), exit = fadeOut(glide(look.still)) + shrinkHorizontally(glide(look.still))) {
            var place by remember { mutableStateOf(Rect.Zero) }
            Tile("Add", ink, shadow, Modifier.control(look, 13.dp, "Add Quick Link") { add(place) }) {
                Box(Modifier.onGloballyPositioned { place = it.boundsInRoot() }.size(LINK).background(ink.copy(alpha = 0.2f), rounded(13.dp)).edged(look, 13.dp), Alignment.Center) { Glyph("plus", 20.dp, ink) }
            }
        }
    }
}

@Composable
private fun Tile(name: String, ink: Color, shadow: Shadow, modifier: Modifier, icon: @Composable () -> Unit) =
    Column(modifier.widthIn(min = 78.dp, max = 112.dp).heightIn(min = TOUCH).padding(horizontal = 6.dp), horizontalAlignment = Alignment.CenterHorizontally) {
        icon()
        Name(name, 13f, ink, Modifier.padding(top = 7.dp), true, shadow)
    }

/** The one search field of a new tab. It turns into the command card. */
@Composable
internal fun StartField(core: Core, stage: PageStage, look: Look, hint: String, beside: Int, above: Int, hidden: () -> Float, press: (Rect) -> Unit) {
    val glass = remember(look.bar, look.light) { Glass.bar(look.bar, look.light).flat(look.light) }
    val mirrored = LocalLayoutDirection.current == LayoutDirection.Rtl
    var place by remember { mutableStateOf(Rect.Zero) }
    Box(
        Modifier
            .layout { inner, limits ->
                val at = field(IntSize(limits.maxWidth, limits.maxHeight), beside, above, mirrored)
                val placed = inner.measure(limits.copy(minWidth = at.width.roundToInt(), maxWidth = at.width.roundToInt(), minHeight = at.height.roundToInt(), maxHeight = at.height.roundToInt()))
                layout(limits.maxWidth, limits.maxHeight) { placed.place(at.left.roundToInt(), at.top.roundToInt()) }
            }
            .onGloballyPositioned { place = it.boundsInRoot() }
            .graphicsLayer { alpha = 1f - part(hidden(), 0f, 0.15f) }
            .effect(core, look, 27.dp)
            .glass(stage, glass, 27.dp)
            .control(look, 27.dp, hint) { press(place) },
        Alignment.CenterStart,
    ) { Hint(hint, look, Modifier.fillMaxWidth()) }
}

@Composable
internal fun Hint(hint: String, look: Look, modifier: Modifier) =
    Row(modifier.padding(horizontal = 20.dp), Arrangement.spacedBy(14.dp), Alignment.CenterVertically) {
        Icon(Icons.SEARCH, 19.dp, look.text, LocalLayoutDirection.current == LayoutDirection.Rtl)
        Label(hint, 17f, look.muted)
    }

// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

package dev.tarn.android.phone

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Shadow
import androidx.compose.ui.graphics.luminance
import androidx.compose.ui.layout.boundsInRoot
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import dev.tarn.android.shell.Core

/** The quick links as a grid. Holding one opens its menu, which grows from the icon at the given place. */
@Composable
internal fun Links(
    core: Core,
    links: List<Site>,
    look: Look,
    ink: Color,
    size: Dp,
    corner: Dp,
    gap: Dp,
    shaded: Boolean,
    hold: ((Site, Rect) -> Unit)?,
) {
    val density = LocalDensity.current
    val columns = if (density.fontScale >= 1.5f) 3 else 4
    val halo = if (ink.luminance() > 0.5f) Color.Black.copy(alpha = 0.4f) else Color.White.copy(alpha = 0.8f)
    val shadow = if (shaded) Shadow(halo, Offset(0f, density.density), 3 * density.density) else null
    Column {
        links.chunked(columns).forEachIndexed { row, sites ->
            if (row > 0) Spacer(Modifier.height(14.dp))
            Row(Modifier.fillMaxWidth()) {
                for (site in sites) {
                    var place by remember { mutableStateOf(Rect.Zero) }
                    Column(
                        Modifier.weight(1f).control(look, corner, null, hold?.let { { it(site, place) } }, "Menu") { core.call(site.command) },
                        horizontalAlignment = Alignment.CenterHorizontally,
                    ) {
                        Box(Modifier.onGloballyPositioned { place = it.boundsInRoot() }) { SiteIcon(site, size, corner, look) }
                        Label(site.title, 12f, ink, Modifier.padding(top = gap, start = 2.dp, end = 2.dp), if (shaded) FontWeight.Medium else FontWeight.Normal, TextAlign.Center, shadow)
                    }
                }
                repeat(columns - sites.size) { Spacer(Modifier.weight(1f)) }
            }
        }
    }
}

// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

package dev.tarn.android.phone

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.requiredSize
import androidx.compose.foundation.layout.size
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.layout.boundsInRoot
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import dev.tarn.android.glass.rounded
import dev.tarn.android.shell.Core
import dev.tarn.android.shell.EDGE
import dev.tarn.android.shell.FRAME
import dev.tarn.android.shell.PageStage
import dev.tarn.android.shell.pane
import dev.tarn.android.tablet.Handle
import dev.tarn.android.tablet.Pane
import dev.tarn.android.tablet.Split
import dev.tarn.android.tablet.at

/** A split on a phone: every page lies beneath its name. */
internal val NAMED = FRAME.copy(name = 48f)

/** The names of a split's pages, the frame around the one the bar belongs to and the handles between them. */
@Composable
internal fun Named(core: Core, stage: PageStage, look: Look, split: Split, slide: Slide, held: (String, Rect) -> Unit, site: () -> Unit) {
    val shape = rounded(NAMED.corner.dp)
    val gap = with(LocalDensity.current) { NAMED.panes.dp.toPx() }
    Box(Modifier.fillMaxSize().graphicsLayer { translationX = slide.by }) {
        for (pane in split.panes) key(pane.tab) {
            val place = pane(pane.place, stage.room, gap)
            fun opens() = core.call("activate", "tab" to pane.tab)
            pane.note?.let { note -> Box(Modifier.at(place).background(look.page, shape).control(look, NAMED.corner.dp, null) { opens() }, Alignment.Center) { Label(note, 15f, look.muted) } }
            Box(Modifier.at(place).then(if (pane.front) Modifier.border(EDGE, look.accent, shape) else Modifier)) {
                if (pane.host.isNotEmpty()) Name(pane, look, { held(pane.tab, it) }, { if (pane.front) site() else opens() }) {
                    if (!pane.front) opens()
                    site()
                }
            }
        }
        for (border in split.borders) key(border.column) { Handle(core, look, border, stage.room) }
    }
}

@Composable
private fun Name(pane: Pane, look: Look, hold: (Rect) -> Unit, press: () -> Unit, site: () -> Unit) {
    val ink = if (pane.warning != null) look.notSecure else look.addressText
    var place by remember { mutableStateOf(Rect.Zero) }
    Row(
        Modifier.fillMaxWidth().height(NAMED.name.dp).onGloballyPositioned { place = it.boundsInRoot() }.semantics { selected = pane.front }.control(look, NAMED.corner.dp, pane.label, { hold(place) }, HOLD, press).padding(3.dp).background(look.addressSolid, rounded(NAMED.corner.dp - 3.dp)).padding(horizontal = 14.dp),
        Arrangement.spacedBy(6.dp, Alignment.CenterHorizontally),
        Alignment.CenterVertically,
    ) {
        if (pane.warning != null) Box(Modifier.size(15.dp), Alignment.Center) {
            Box(Modifier.requiredSize(TOUCH).control(look, 24.dp, "${pane.warning}, ${pane.host}", press = site), Alignment.Center) { Icon(Icons.SHIELD_WARNING, 15.dp, ink) }
        } else if (pane.secure) Icon(Icons.LOCK, 13.dp, ink)
        SiteName(pane.host, 13f, ink, Modifier.weight(1f, false).clearAndSetSemantics {})
    }
}

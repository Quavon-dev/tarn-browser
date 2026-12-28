// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

package dev.tarn.android.phone

import androidx.compose.animation.core.Animatable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.paneTitle
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.dp
import dev.tarn.android.cards.Glyph
import dev.tarn.android.glass.Glass
import dev.tarn.android.glass.glass
import dev.tarn.android.glass.solid
import dev.tarn.android.shell.Core
import dev.tarn.android.shell.PageStage
import org.json.JSONObject

private val AROUND = 10.dp
private val RISES = 56.dp
private val LEAST = 160.dp

/**
 * A page over the tab's own: a link to look into, a sign-in or an extension's pop-up. It floats as a
 * card above its site and the way to close it. An extension's is as large as it asks to be.
 */
@Composable
internal fun PageSheet(core: Core, stage: PageStage, look: Look, sheet: JSONObject) {
    val glass = remember(look.bar, look.light) { Glass.bar(look.bar, look.light).copy(frosted = true) }
    val peek = sheet.getString("kind") == "peek"
    val asked = core.popupSize.takeIf { sheet.getString("kind") == "extension" }
    val density = LocalDensity.current
    val risen = remember { Animatable(0f) }
    var foot by remember { mutableIntStateOf(0) }
    val below = below()
    LaunchedEffect(Unit) { risen.animateTo(1f, motion(look.still)) }
    LaunchedEffect(stage) { snapshotFlow { risen.value }.collect { stage.raise(it, if (look.still) 0f else with(density) { RISES.toPx() }) } }
    DisposableEffect(stage) { onDispose { stage.lower() } }
    BoxWithConstraints(Modifier.fillMaxSize().statusBarsPadding().imePadding().semantics { paneTitle = sheet.getString("title") }, Alignment.BottomCenter) {
        SideEffect {
            with(density) {
                val (wide, high) = maxWidth - AROUND * 2 to maxHeight - AROUND * 2 - foot.toDp()
                stage.beneath = false
                stage.covered = foot + AROUND.roundToPx()
                stage.sized(AROUND.roundToPx(), asked?.let { (w, h) -> IntSize(w.dp.coerceIn(minOf(LEAST, wide), wide).roundToPx(), h.dp.coerceIn(minOf(LEAST, high), maxOf(LEAST, high)).roundToPx()) })
            }
        }
        Row(
            Modifier.widthIn(max = 560.dp).fillMaxWidth().onSizeChanged { foot = it.height }.graphicsLayer { alpha = part(risen.value, 0.3f, 0.9f) }.padding(horizontal = 22.dp).padding(bottom = below),
            Arrangement.spacedBy(12.dp),
            Alignment.CenterVertically,
        ) {
            Round(stage, glass, look, "close", "Close") { core.call("closeSheet") }
            Box(Modifier.weight(1f), Alignment.Center) { Origin(sheet, look, glass) }
            sheet.optJSONObject("summarise")?.let { act -> Round(stage, glass, look, act.getString("glyph"), act.getString("label")) { core.call(act.getJSONObject("call")) } }
            if (peek) Round(stage, glass, look, "external-link", "Open in New Tab") { core.call("openSheet") } else Box(Modifier.size(TOUCH))
        }
    }
}

@Composable
private fun Round(stage: PageStage, glass: Glass, look: Look, glyph: String, name: String, press: () -> Unit) =
    Box(Modifier.size(TOUCH).glass(stage, glass, 24.dp).control(look, 24.dp, name, press = press), Alignment.Center) { Glyph(glyph, 20.dp, look.text) }

/** The site of the page above, on the opaque fill of the address; an extension's page has only its name. */
@Composable
private fun Origin(sheet: JSONObject, look: Look, glass: Glass) {
    val site = sheet.getString("site")
    val insecure = sheet.getBoolean("insecure")
    val ink = if (insecure) look.notSecure else look.addressText
    val shown = site.ifEmpty { sheet.getString("title") }
    Row(
        Modifier.solid(glass.copy(fill = look.addressSolid), 17.dp).semantics(true) { contentDescription = sheet.getString("spoken") }.heightIn(min = 34.dp).padding(horizontal = 14.dp, vertical = 5.dp),
        Arrangement.spacedBy(6.dp),
        Alignment.CenterVertically,
    ) {
        if (insecure) Icon(Icons.SHIELD_WARNING, 15.dp, ink) else if (site.isEmpty()) Glyph("braces", 14.dp, look.addressText)
        val words = Modifier.weight(1f, fill = false).clearAndSetSemantics {}
        if (site.isEmpty()) Label(shown, 13.5f, ink, words, FontWeight.Medium, family = null) else SiteName(site, 13.5f, ink, words, FontWeight.Medium)
    }
}

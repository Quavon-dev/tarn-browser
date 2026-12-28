// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

package dev.tarn.android.tablet

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.platform.LocalWindowInfo
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import dev.tarn.android.glass.Glass
import dev.tarn.android.glass.glass
import dev.tarn.android.glass.rounded
import dev.tarn.android.phone.Grown
import dev.tarn.android.phone.Label
import dev.tarn.android.phone.Look
import dev.tarn.android.phone.Presence
import dev.tarn.android.phone.SiteIcon
import dev.tarn.android.phone.TOUCH
import dev.tarn.android.phone.control
import dev.tarn.android.phone.floating
import dev.tarn.android.phone.objects
import dev.tarn.android.phone.raised
import dev.tarn.android.shell.Core
import dev.tarn.android.shell.PageStage
import org.json.JSONObject

private val CARD = 124.dp

/** The keys of a hardware keyboard and what they do. */
@Composable
internal fun Shortcuts(core: Core, stage: PageStage, look: Look, presence: Presence, change: () -> Unit, close: () -> Unit) {
    val list = remember(core) { core.call("shortcuts") as? JSONObject } ?: return
    val glass = remember(look.card, look.light) { Glass.card(look.card, look.light) }
    val from = LocalWindowInfo.current.containerSize.run { Rect(width * 0.45f, height * 0.45f, width * 0.55f, height * 0.55f) }
    val room = floating()
    Grown(stage, glass, list.getString("title"), from, 22.dp, 22.dp, presence, look.still, close, { screen ->
        val inside = room(screen)
        val width = minOf(760.dp.toPx(), screen.width - 48.dp.toPx())
        val left = (screen.width - width) / 2
        Rect(left, minOf(inside.top, 64.dp.toPx()), left + width, screen.height - 48.dp.toPx())
    }) {
        Column(Modifier.verticalScroll(rememberScrollState()).padding(horizontal = 22.dp, vertical = 18.dp)) {
            Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
                Label(list.getString("title"), 19f, look.text, Modifier.weight(1f).semantics { heading() }, FontWeight.SemiBold)
                Box(Modifier.heightIn(min = TOUCH).control(look, 14.dp, null, press = change).padding(horizontal = 12.dp), Alignment.Center) { Label("Change…", 15f, look.accent, weight = FontWeight.Medium) }
            }
            BoxWithConstraints(Modifier.fillMaxWidth()) {
                val sections = list.getJSONArray("sections").objects()
                if (maxWidth < 560.dp) Column { sections.forEach { Keys(it, look) } }
                else Row(horizontalArrangement = Arrangement.spacedBy(32.dp)) { for (side in halves(sections) { it.getJSONArray("rows").length() + 2 }) Column(Modifier.weight(1f)) { side.forEach { Keys(it, look) } } }
            }
        }
    }
}

/** [list] in two parts that are about as long, in its own order. */
internal fun <T> halves(list: List<T>, tall: (T) -> Int): List<List<T>> {
    val all = list.sumOf(tall)
    val at = (0..list.size).minBy { cut -> kotlin.math.abs(all - 2 * list.take(cut).sumOf(tall)) }
    return listOf(list.take(at), list.drop(at))
}

@Composable
private fun Keys(section: JSONObject, look: Look) {
    Label(section.getString("title"), 13f, look.muted, Modifier.padding(top = 18.dp, bottom = 4.dp).semantics { heading() }, FontWeight.SemiBold)
    for (row in section.getJSONArray("rows").objects()) Row(Modifier.fillMaxWidth().heightIn(min = 34.dp).semantics(true) {}, Arrangement.spacedBy(12.dp), Alignment.CenterVertically) {
        Label(row.getString("label"), 15f, look.text, Modifier.weight(1f), lines = 2)
        Label(row.getString("keys"), 13f, look.text, Modifier.background(look.text.copy(alpha = 0.08f), rounded(7.dp)).padding(horizontal = 9.dp, vertical = 4.dp), FontWeight.Medium)
    }
}

/** The recent tabs while Ctrl is held. Letting go shows the marked one. */
@OptIn(ExperimentalLayoutApi::class)
@Composable
internal fun BoxScope.RecentTabs(stage: PageStage, core: Core, state: TabletState, recent: Recent, presence: Presence) {
    val look = state.phone.look
    val glass = remember(look.card, look.light) { Glass.card(look.card, look.light) }
    val named = state.tabs[recent.tabs.getOrNull(recent.at)]?.site?.title.orEmpty()
    Column(
        Modifier
            .align(Alignment.Center)
            .padding(24.dp)
            .graphicsLayer { alpha = presence.value.coerceIn(0f, 1f) }
            .glass(stage, glass, 22.dp)
            .padding(10.dp)
            .semantics {
                contentDescription = named
                liveRegion = LiveRegionMode.Assertive
            },
        Arrangement.spacedBy(8.dp),
        Alignment.CenterHorizontally,
    ) {
        FlowRow(maxItemsInEachRow = 5) {
            recent.tabs.forEachIndexed { at, id ->
                val tab = state.tabs[id] ?: return@forEachIndexed
                Column(
                    Modifier
                        .width(CARD)
                        .heightIn(min = TOUCH)
                        .then(if (at != recent.at) Modifier else if (look.bar.alpha < 1f) Modifier.background(state.selected, rounded(14.dp)).rimmed(state, 14.dp) else Modifier.raised(look, look.raised, 14.dp))
                        .semantics { selected = at == recent.at }
                        .control(look, 14.dp, null) { core.call("switch", "tab" to id) }
                        .padding(horizontal = 10.dp, vertical = 14.dp),
                    Arrangement.spacedBy(9.dp),
                    Alignment.CenterHorizontally,
                ) {
                    Box { SiteIcon(tab.site, 40.dp, 10.dp, look) }
                    Name(tab.site.title, 13f, look.text, strong = at == recent.at)
                }
            }
        }
        Label(recent.hint, 13f, look.muted, Modifier.padding(bottom = 4.dp), lines = 2, align = TextAlign.Center)
    }
}

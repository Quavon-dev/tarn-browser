// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

package dev.tarn.android.phone

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.layout.boundsInRoot
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.TextFieldValue
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import dev.tarn.android.cards.Glyph
import dev.tarn.android.glass.Finish
import dev.tarn.android.glass.Glass
import dev.tarn.android.glass.rounded
import dev.tarn.android.shell.Core
import dev.tarn.android.shell.PageStage

internal class Part(val title: String?, val cluster: Cluster?, val tabs: List<Tab>) {
    val key get() = "title ${tabs.first().kind} ${cluster?.folder} ${cluster?.id}"
}

/** All tabs of the space as a list: the favourites, the pinned ones, each folder and group, and the rest. */
internal fun Deck.parts() = listOf(Part("Favorites", null, tiles)) + tabs.groupBy { cluster(it) to it.kind }.map { (of, tabs) ->
    Part(of.first?.name ?: if (of.second == PINNED) "Pinned" else "Tabs", of.first, tabs)
}

/** Searches the tabs and lists them, growing out of the button at [from]. */
@Composable
internal fun TabList(core: Core, stage: PageStage, state: PhoneState, deck: Deck, presence: Presence, from: Rect, close: () -> Unit, open: (Tab) -> Unit, around: Around) {
    val look = state.look
    val glass = remember(look.card, look.light) { Glass.card(look.card, look.light) }
    val panel by core.part("panel")
    val focus = remember { FocusRequester() }
    var text by remember { mutableStateOf(TextFieldValue()) }
    fun type(typed: TextFieldValue) {
        val changed = typed.text != text.text
        text = typed
        if (changed) core.call("panelText", "text" to typed.text)
    }
    DisposableEffect(Unit) { onDispose { if (text.text.isNotEmpty()) core.call("panelText", "text" to "") } }
    LaunchedEffect(Unit) { if (deck.tabs.size > FEW) focus.requestFocus() }
    val found = panel.optJSONArray("found")?.objects()?.map(::tab)
    val parts = if (found != null) listOf(Part(null, null, found)) else remember(deck) { deck.parts() }
    val hint = panel.optJSONObject("search")?.optString("hint") ?: "Search tabs"
    Grown(stage, glass, "Search Tabs", from, 24.dp, 32.dp, presence, look.still, close, floating(TALL)) {
        Column(Modifier.fillMaxSize().padding(start = 14.dp, top = 14.dp, end = 14.dp)) {
            Row(
                Modifier.fillMaxWidth().heightIn(min = TOUCH).background(look.field, rounded(24.dp)).edged(look, 24.dp).padding(start = 16.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Icon(Icons.SEARCH, 20.dp, look.text, LocalLayoutDirection.current == LayoutDirection.Rtl)
                Box(Modifier.weight(1f).padding(horizontal = 10.dp), Alignment.CenterStart) {
                    if (text.text.isEmpty()) Label(hint, 17f, look.muted)
                    Field(text, ::type, look, Modifier.focusRequester(focus).semantics { contentDescription = hint }, KeyboardType.Text, ImeAction.Search) { found?.firstOrNull()?.let(open) }
                }
                Box(Modifier.size(TOUCH).control(look, 24.dp, if (text.text.isEmpty()) "Done" else "Clear") { if (text.text.isEmpty()) close() else type(TextFieldValue("", TextRange.Zero)) }, Alignment.Center) {
                    Icon(Icons.CLOSE, 17.dp, look.text)
                }
            }
            panel.words("empty")?.let { Label(it, 15f, look.text, Modifier.padding(16.dp)) }
            LazyColumn(Modifier.weight(1f).fillMaxWidth().padding(top = 6.dp)) {
                for (part in parts) if (part.tabs.isNotEmpty()) {
                    if (part.title != null) item(part.key) { Title(part, look, core, around) }
                    items(part.tabs, { it.id }) { tab -> Entry(tab, deck, core, look, { open(tab) }) { place -> tabMenu(core, tab.site, place, 9.dp)?.let(around.ask) } }
                }
            }
        }
    }
}

private const val FEW = 8
private val TALL = 640.dp

@Composable
private fun Title(part: Part, look: Look, core: Core, around: Around) {
    var place by remember { mutableStateOf(Rect.Zero) }
    val name = Modifier.fillMaxWidth().heightIn(min = if (part.cluster == null) 40.dp else TOUCH).onGloballyPositioned { place = it.boundsInRoot() }
    Row(
        (if (part.cluster == null) name else name.control(look, 12.dp, null) { around.ask(clusterMenu(core, part.cluster, place)) }).semantics { heading() }.padding(horizontal = 6.dp),
        Arrangement.spacedBy(8.dp),
        Alignment.CenterVertically,
    ) {
        part.cluster?.let { ClusterMark(it, 16.dp, look) }
        Label(part.title.orEmpty(), 14f, look.muted, Modifier.weight(1f), FontWeight.SemiBold)
        if (part.cluster != null) Glyph("ellipsis", 18.dp, look.muted)
    }
}

@Composable
private fun Entry(tab: Tab, deck: Deck, core: Core, look: Look, open: () -> Unit, menu: (Rect) -> Unit) {
    var place by remember { mutableStateOf(Rect.Zero) }
    val shape = rounded(14.dp)
    Row(
        Modifier.fillMaxWidth().heightIn(min = 56.dp).then(if (tab.id == deck.active) Modifier.background(look.field, shape) else Modifier),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Row(
            Modifier.weight(1f).heightIn(min = 56.dp).semantics { selected = tab.id == deck.active }.acts(core, tab.id, deck).control(look, 14.dp, tab.spoken, { menu(place) }, HOLD, open).padding(horizontal = 6.dp, vertical = 6.dp),
            Arrangement.spacedBy(13.dp),
            Alignment.CenterVertically,
        ) {
            Box(Modifier.onGloballyPositioned { place = it.boundsInRoot() }) { SiteIcon(tab.site, 34.dp, 9.dp, look) }
            Column(Modifier.weight(1f)) {
                Label(tab.title, 15f, look.text)
                if (tab.host.isNotEmpty() && tab.host != tab.title) SiteName(tab.host, 13f, look.muted, family = Finish.family)
            }
            Signs(tab.copy(asleep = false), look)
        }
        if (tab.kind == LOOSE || !tab.asleep) Box(Modifier.size(TOUCH).control(look, 24.dp, tab.closes) { core.call("close", "tab" to tab.id) }, Alignment.Center) { Icon(Icons.CLOSE, 16.dp, look.text) }
    }
}

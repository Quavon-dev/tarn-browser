// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

package dev.tarn.android.settings

import android.view.View
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.WindowInsetsSides
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.foundation.layout.only
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.paneTitle
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogWindowProvider
import dev.tarn.android.glass.fit
import dev.tarn.android.glass.rounded
import dev.tarn.android.phone.keepPrivate
import dev.tarn.android.shell.Core
import org.json.JSONArray
import org.json.JSONObject

private val TWO_COLUMNS = 720.dp
private val LIST = 320.dp
private val READABLE = 720.dp

/** Settings, over the whole window: a list that opens pages, or on a wide window the list beside its page. Tell the core `front` before showing it, and pass as `page` what a `show` of `settings:<page>` names. */
@Composable
fun Settings(core: Core, page: String? = null, close: () -> Unit) {
    val theme by core.part("theme")
    val prompts by core.part("prompts")
    if (theme.length() == 0) return
    val look = remember(theme) { Look(theme) }
    val trail = remember(core) { Trail { core.call("settingsPage", "id" to it) } }
    DisposableEffect(trail) { onDispose { core.call("settingsPage", "id" to null) } }
    var query by remember { mutableStateOf("") }
    val list = remember { LazyListState() }
    BoxWithConstraints(Modifier.fillMaxSize().background(look.page).windowInsetsPadding(WindowInsets.safeDrawing.only(WindowInsetsSides.Horizontal + WindowInsetsSides.Top)).imePadding()) {
        val two = maxWidth >= TWO_COLUMNS
        val wide = maxWidth
        LaunchedEffect(page) { page?.let { trail.turn(it) } }
        LaunchedEffect(two) { if (two && trail.top == null) trail.open("general") }
        val back = {
            if (trail.depth == 1 && trail.top?.id == page) close()
            else if (!two || trail.depth > 1) trail.back()
        }
        val acts = rememberActs(core, trail, back)
        BackHandler(prompts.isNull("card")) {
            when {
                trail.depth > (if (two) 1 else 0) -> back()
                query.isNotEmpty() -> query = ""
                else -> close()
            }
        }
        CompositionLocalProvider(LocalLook provides look, LocalActs provides acts, LocalCore provides core) {
            val sections: @Composable (Modifier) -> Unit = { Sections(core, trail, list, query, { query = it }, two, close, it) }
            if (two) Row(Modifier.fillMaxSize()) {
                sections(Modifier.width(LIST).fillMaxHeight())
                Box(Modifier.weight(1f).fillMaxHeight(), Alignment.TopCenter) { Page(core, trail, wide - LIST, back.takeIf { trail.depth > 1 }) }
            } else if (trail.top == null) sections(Modifier.fillMaxSize())
            else Page(core, trail, wide, back)
            acts.asked?.let { asked -> Question(asked.question, acts::answer) }
        }
    }
}

@Composable
private fun Sections(core: Core, trail: Trail, list: LazyListState, query: String, type: (String) -> Unit, two: Boolean, close: () -> Unit, modifier: Modifier) {
    val settings by core.part("settings")
    val look = LocalLook.current
    val acts = LocalActs.current
    val found = remember(query, settings) { if (query.isBlank()) emptyList() else (core.call("settingsSearch", "text" to query) as? JSONArray).objects() }
    val go = { row: JSONObject -> if (two && row.has("opens")) trail.turn(row.getString("opens"), row.words("row")) else acts.run(row) }
    Column(modifier.padding(horizontal = 16.dp)) {
        Row(Modifier.fillMaxWidth().padding(vertical = 6.dp), verticalAlignment = Alignment.CenterVertically) {
            Heading("Settings", 28f, Modifier.weight(1f))
            Push("Done", press = close)
        }
        Field(JSONObject().put("label", "Search settings").put("hint", "Search settings").put("value", query), Modifier.padding(bottom = 12.dp), "search", typed = type)
        LazyColumn(Modifier.fillMaxSize(), list, PaddingValues(bottom = 24.dp + beneath())) {
            if (query.isNotBlank()) {
                if (found.isEmpty()) item { Words("Nothing found.", 15f, look.muted, Modifier.padding(16.dp).semantics { liveRegion = LiveRegionMode.Polite }) }
                items(found.size) { at -> Grouped(at == 0, at == found.lastIndex) { Entry(found[at].getString("label"), found[at].words("note"), found[at], false) { go(found[at]) } } }
            } else {
                val sections = settings.objects("sections")
                val shown = trail.top?.id
                items(sections.size) { at ->
                    val section = sections[at]
                    Grouped(at == 0, at == sections.lastIndex) { Entry(section.getString("name"), null, section, two && shown == section.getString("opens")) { go(section) } }
                }
            }
        }
    }
}

@Composable
private fun Entry(name: String, note: String?, of: JSONObject, chosen: Boolean, press: () -> Unit) {
    val look = LocalLook.current
    Row(
        Modifier.fillMaxWidth().then(if (chosen) Modifier.background(look.selected) else Modifier).pressed(shape = LocalRing.current, press = press).heightIn(min = 56.dp).padding(horizontal = 16.dp, vertical = 10.dp),
        Arrangement.spacedBy(14.dp),
        Alignment.CenterVertically,
    ) {
        Tile(of.getString("glyph"), of.color("color") ?: look.accent)
        Column(Modifier.weight(1f)) {
            Words(name, 16f, look.text, weight = if (chosen) FontWeight.SemiBold else FontWeight.Normal)
            note?.let { Words(it, 13.5f, look.muted) }
        }
        Glyph("chevron-right", 18.dp, look.muted)
    }
}

/** One row of a group: the first and the last round its corners, a hairline parts the others. */
@Composable
internal fun Grouped(first: Boolean, last: Boolean, row: @Composable () -> Unit) {
    val look = LocalLook.current
    val (top, bottom) = (if (first) look.corner else 0.dp) to if (last) look.corner else 0.dp
    Column(Modifier.fillMaxWidth().clip(RoundedCornerShape(top.fit(), top.fit(), bottom.fit(), bottom.fit())).background(look.group)) {
        CompositionLocalProvider(LocalRing provides ring(top.fit(), bottom.fit()), content = row)
        if (!last) Box(Modifier.fillMaxWidth().padding(start = 16.dp).height(1.dp).background(look.hairline))
    }
}

/** The system's bar, which a list scrolls under. */
@Composable
internal fun beneath() = WindowInsets.navigationBars.asPaddingValues().calculateBottomPadding()

/** What a page's list shows one below the other. */
internal class Piece(val key: String, val row: JSONObject? = null, val title: String? = null, val note: String? = null, val first: Boolean = false, val last: Boolean = false)

private val BARE = setOf("themes", "shield")

internal fun pieces(blocks: List<JSONObject>): List<Piece> = blocks.flatMapIndexed { at, block ->
    val rows = block.objects("rows")
    buildList {
        add(Piece("title:$at", title = block.words("title").orEmpty()))
        fun ends(ix: Int) = rows.getOrNull(ix)?.let { it.getString("kind") in BARE } ?: true
        rows.forEachIndexed { ix, row -> add(Piece("row:${row.getString("key")}", row, first = ends(ix - 1), last = ends(ix + 1))) }
        block.words("note")?.let { add(Piece("note:$at", note = it)) }
    }
}

@Composable
private fun Page(core: Core, trail: Trail, width: Dp, back: (() -> Unit)?) {
    val page by core.part("settingsPage")
    val stop = trail.top ?: return
    if (page.words("id") != stop.id) return
    val look = LocalLook.current
    val pieces = remember(page) { pieces(page.objects("blocks")) }
    val title = page.getString("title")
    val acts = LocalActs.current
    val asks = pieces.any { it.row?.getString("kind") == "question" }
    key(stop) {
        LaunchedEffect(asks) { if (asks) stop.list.animateScrollToItem(0) }
        LaunchedEffect(stop) {
            val at = pieces.indexOfFirst { it.key == "row:${stop.row}" }
            stop.row = null
            if (at > 0) stop.list.scrollToItem(at)
        }
        Column(Modifier.widthIn(max = READABLE).fillMaxSize().semantics { paneTitle = title }) {
            Row(Modifier.fillMaxWidth().padding(start = 4.dp, end = 16.dp, top = 6.dp, bottom = 6.dp).heightIn(min = TOUCH), Arrangement.spacedBy(4.dp), Alignment.CenterVertically) {
                if (back != null) Small("chevron-left", "Back", press = back)
                Heading(title, 22f, Modifier.weight(1f).padding(start = if (back != null) 0.dp else 12.dp))
                page.optJSONObject("cancel")?.let { cancel -> Push("Cancel") { acts.send(cancel) } }
            }
            page.optJSONObject("message")?.let { message ->
                val color = if (message.getString("tone") == "warning") look.warning else look.sheetText
                Words(
                    message.getString("text"),
                    14.5f,
                    color,
                    Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 4.dp).background(look.sheet, rounded(12.dp)).padding(horizontal = 14.dp, vertical = 10.dp).semantics { liveRegion = LiveRegionMode.Polite },
                )
            }
            CompositionLocalProvider(LocalRoomy provides (width >= 560.dp && LocalDensity.current.fontScale <= 1.3f)) {
                LazyColumn(Modifier.fillMaxSize(), stop.list, PaddingValues(start = 16.dp, end = 16.dp, bottom = 32.dp + beneath())) { items(pieces, { it.key }) { Shown(it) } }
            }
        }
    }
}

@Composable
private fun Shown(piece: Piece) {
    val row = piece.row
    when {
        row == null && piece.title != null -> if (piece.title.isEmpty()) Box(Modifier.height(14.dp)) else Heading(piece.title, 16f, Modifier.padding(start = 4.dp, top = 22.dp, bottom = 8.dp))
        row == null -> Words(piece.note.orEmpty(), 13.5f, LocalLook.current.muted, Modifier.padding(horizontal = 16.dp, vertical = 8.dp))
        row.getString("kind") in BARE -> Box(Modifier.padding(bottom = if (piece.last) 0.dp else 14.dp)) { Row(row) }
        else -> Grouped(piece.first, piece.last) { Row(row) }
    }
}

/** A sheet of its own over Settings, in the colours no theme can make unreadable. */
@Composable
internal fun Sheet(close: () -> Unit, content: @Composable ColumnScope.() -> Unit) = Dialog(close) {
    val view = LocalView.current
    DisposableEffect(view) {
        (view.parent as? View)?.keepPrivate()
        (view.parent as? DialogWindowProvider)?.window?.decorView?.filterTouchesWhenObscured = true
        onDispose { }
    }
    Column(
        Modifier.widthIn(max = 420.dp).fillMaxWidth().clip(rounded(20.dp)).background(LocalLook.current.sheet).padding(vertical = 14.dp).verticalScroll(rememberScrollState()),
        content = content,
    )
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
internal fun Question(question: JSONObject, answer: (Boolean) -> Unit) = Sheet({ answer(false) }) {
    val look = LocalLook.current
    Column(Modifier.padding(horizontal = 20.dp, vertical = 6.dp), Arrangement.spacedBy(8.dp)) {
        Words(question.getString("title"), 18f, look.sheetText, weight = FontWeight.SemiBold)
        Words(question.getString("detail"), 15f, look.sheetMuted)
        FlowRow(Modifier.fillMaxWidth(), Arrangement.spacedBy(8.dp, Alignment.End)) {
            Push("Cancel", sheet = true) { answer(false) }
            Push(question.getString("act"), danger = question.optBoolean("danger"), main = !question.optBoolean("danger"), sheet = true) { answer(true) }
        }
    }
}

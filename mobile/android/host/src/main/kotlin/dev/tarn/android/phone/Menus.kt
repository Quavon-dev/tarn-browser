// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

package dev.tarn.android.phone

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.text.BasicText
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import dev.tarn.android.cards.Glyph
import dev.tarn.android.shell.Core
import org.json.JSONObject

/** Choices that grow out of the control at [from]. [again] asks the core for them anew, which numbers them for the window as it is; [choose] answers with the form a choice asks for. */
internal class Menu(val name: String, val from: Rect, val corner: Dp, val items: List<Held>, val again: () -> Menu? = { null }, val choose: (String) -> Form?)

/** The menu of a tab, or of a quick link; null where there is nothing to choose. */
internal fun tabMenu(core: Core, site: Site, from: Rect, corner: Dp): Menu? {
    val (link, tab) = site.link to site.tab
    val items = menu(if (link != null) core.call("linkMenu", "link" to link) else core.call("tabMenu", "tab" to tab))
    if (items.isEmpty()) return null
    return Menu(site.title, from, corner, items, { tabMenu(core, site, from, corner) }) { id ->
        val answer = if (link != null) core.call("linkCommand", "link" to link, "id" to id) else core.call("tabCommand", "tab" to tab, "id" to id)
        val edit = (answer as? JSONObject)?.optJSONObject("edit")
        when {
            answer == "rename" -> Form("Rename", site.title, null, from) { name, _ ->
                core.call("rename", "tab" to tab, "text" to name)
                null
            }
            edit != null -> {
                val at = if (edit.isNull("link")) null else edit.getInt("link")
                Form(if (at == null) "Add Quick Link" else "Edit Link", edit.getString("name"), edit.getString("url"), from) { name, url ->
                    core.call("saveLink", "link" to at, "name" to name, "url" to url) as? String
                }
            }
            else -> null
        }
    }
}

/** The icons a group or folder can have. */
internal fun signs(symbols: List<String>, now: String): List<Held> =
    listOf(Held("No Icon", true, ICON, now.isEmpty()), Held("Emoji…", true, "emoji")) + symbols.map {
        val name = it.split('-').filter { word -> word.toIntOrNull() == null }.joinToString(" ") { word -> word.replaceFirstChar(Char::uppercase) }
        Held(name, true, "$ICON$it", it == now, it)
    }

/** Hands the icon chosen among [signs] to [edit], or answers with the form for an emoji. */
internal fun signed(id: String, symbols: List<String>, now: String, from: Rect, edit: (String) -> Unit): Form? {
    if (id != "emoji") edit(id.removePrefix(ICON)).also { return null }
    return Form("Emoji", now.takeIf { it !in symbols }.orEmpty(), null, from, "Emoji") { emoji, _ ->
        edit(emoji)
        null
    }
}

/** What can be done with a group of tabs, or with a folder. */
internal fun clusterMenu(core: Core, cluster: Cluster, from: Rect): Menu {
    val panel = core.part("panel").value.optJSONArray("symbols")
    val symbols = List(panel?.length() ?: 0) { panel!!.getString(it) }
    fun edit(field: String, value: Any) = core.call("group", "id" to cluster.id, "folder" to cluster.folder, field to value)
    val items = listOfNotNull(
        Held("Rename", true, "rename", glyph = "pencil"),
        Held("Icon", true, "", glyph = "palette", items = signs(symbols, cluster.icon)).takeIf { symbols.isNotEmpty() },
        Held(if (cluster.collapsed) "Expand" else "Collapse", true, "collapse", glyph = "chevrons-up-down").takeIf { !cluster.folder },
        Held("Close Group", true, "close", glyph = "close").takeIf { !cluster.folder },
    )
    return Menu(cluster.name, from, 15.dp, items) { id ->
        when (id) {
            "rename" -> Form(if (cluster.folder) "Rename Folder" else "Rename Group", cluster.name, null, from) { name, _ ->
                edit("name", name)
                null
            }
            "collapse" -> edit("collapsed", !cluster.collapsed).let { null }
            "close" -> core.call("closeGroup", "id" to cluster.id).let { null }
            else -> signed(id, symbols, cluster.icon, from) { edit("icon", it) }
        }
    }
}

/** Everything about the tabs that has no place of its own in the overview. */
internal fun overviewMenu(core: Core, deck: Deck, from: Rect, open: (String) -> Unit, search: () -> Unit): Menu {
    val panel = core.part("panel").value
    val closed = panel.optJSONArray("closed").objects()
    val acts = panel.optJSONArray("acts").objects().map(::act) + listOfNotNull(deck.private)
    fun library() = core.part("panel").value.optJSONArray("library").objects().map(::act)
    val library = library().map { act ->
        Held(act.label, act.enabled, "$OPENS${act.opens}", glyph = act.glyph, ring = if (act.opens == "downloads") ({ library().find { it.opens == act.opens }?.ring }) else null)
    }
    val items = listOfNotNull(
        Held("Search Tabs", true, "search", glyph = "search"),
        Held("Find in Tabs", true, "${OPENS}findTabs", glyph = "file-text"),
        Held("Recently Closed", true, "", glyph = "undo-2", items = closed.mapIndexed { ix, row -> Held(row.getString("label"), true, "$CLOSED$ix") }).takeIf { closed.isNotEmpty() },
    ) + acts.mapIndexed { ix, act -> Held(act.label, act.enabled, "$ACT$ix", glyph = act.glyph) } + Held("Library", true, "", glyph = "library", items = library)
    return Menu("Search and Actions", from, 24.dp, items) { id ->
        when {
            id == "search" -> search()
            id.startsWith(OPENS) -> open(id.removePrefix(OPENS))
            id.startsWith(CLOSED) -> core.call(closed[id.removePrefix(CLOSED).toInt()].getJSONObject("call"))
            else -> acts[id.removePrefix(ACT).toInt()].call?.let(core::call)
        }
        null
    }
}

private const val ICON = "icon:"
private const val OPENS = "opens:"
private const val CLOSED = "closed:"
private const val ACT = "act:"

/** The symbol or emoji of a group or folder. */
@Composable
internal fun ClusterMark(cluster: Cluster, size: Dp, look: Look) = when {
    cluster.icon.isEmpty() -> Glyph(if (cluster.folder) "folder" else "group", size, cluster.tint ?: look.text)
    cluster.icon.all { it in 'a'..'z' || it == '-' || it.isDigit() } -> Glyph(cluster.icon, size, cluster.tint ?: look.text)
    else -> Box(Modifier.size(size), Alignment.Center) {
        BasicText(cluster.icon, Modifier.clearAndSetSemantics {}, TextStyle(fontSize = with(LocalDensity.current) { (size * 0.8f).toSp() }), softWrap = false)
    }
}

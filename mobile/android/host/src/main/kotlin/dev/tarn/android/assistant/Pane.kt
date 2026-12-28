// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

package dev.tarn.android.assistant

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.semantics.disabled
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextDirection
import androidx.compose.ui.text.input.TextFieldValue
import androidx.compose.ui.unit.dp
import dev.tarn.android.glass.rounded
import dev.tarn.android.phone.Label
import dev.tarn.android.phone.TOUCH
import dev.tarn.android.phone.Wrong
import dev.tarn.android.phone.control
import dev.tarn.android.phone.edged
import dev.tarn.android.phone.objects
import dev.tarn.android.phone.words
import dev.tarn.android.settings.Glyph
import org.json.JSONArray
import org.json.JSONObject

/** What lies in the place of the chat while one picks from it: saved chats, tabs, notes or the model. */
@Composable
internal fun Pane(kit: Kit, pane: JSONObject) {
    val choices = pane.optJSONArray("choices")
    if (choices != null) return Column(Modifier.fillMaxSize().verticalScroll(rememberScrollState()).padding(vertical = 8.dp), Arrangement.spacedBy(12.dp)) {
        for (at in 0 until choices.length()) Column(Modifier.fillMaxWidth().background(kit.look.tile, rounded(16.dp))) { for (choice in choices.getJSONArray(at).objects()) Row(kit, choice) }
    }
    Column(Modifier.fillMaxSize().padding(top = 8.dp), Arrangement.spacedBy(8.dp)) {
        val rename = pane.optJSONObject("rename")
        if (rename != null) key(rename.getLong("id")) { Rename(kit, rename) }
        else pane.optJSONObject("search")?.let { search ->
            var value by remember { mutableStateOf(search.getString("text").let { TextFieldValue(it, TextRange(it.length)) }) }
            Framed(kit) {
                Entry(kit, value, search.getString("hint"), 1) {
                    val changed = it.text != value.text
                    value = it
                    if (changed) kit.doing.send(search.getJSONObject("call"), "text" to it.text)
                }
            }
        }
        Rows(kit, pane.optJSONArray("rows"), pane.words("empty"))
    }
}

/** The commands a question that starts with a slash may mean. */
@Composable
internal fun Commands(kit: Kit, commands: JSONObject) = Rows(kit, commands.optJSONArray("rows"), commands.words("empty"))

@Composable
private fun Rows(kit: Kit, rows: JSONArray?, empty: String?) = LazyColumn(Modifier.fillMaxSize()) {
    empty?.let { item { Label(it, 15f, kit.look.muted, Modifier.padding(8.dp), lines = 4) } }
    items(rows.objects()) { Row(kit, it) }
}

@Composable
private fun Row(kit: Kit, row: JSONObject) = Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
    val look = kit.look
    val chosen = row.optBoolean("chosen")
    Row(
        Modifier
            .weight(1f)
            .heightIn(min = 52.dp)
            .then(if (row.has("chosen")) Modifier.semantics { selected = chosen } else Modifier)
            .then(if (row.isNull("call")) Modifier.alpha(0.6f).semantics(mergeDescendants = true) { disabled() } else Modifier.control(look, 14.dp, null) { kit.doing.run(row) })
            .padding(horizontal = 8.dp, vertical = 6.dp),
        Arrangement.spacedBy(10.dp),
        Alignment.CenterVertically,
    ) {
        Column(Modifier.weight(1f)) {
            Label(row.getString("label"), 16f, look.text, lines = 2, direction = TextDirection.Content)
            row.words("detail")?.let { Label(it, 13f, look.muted, lines = 2) }
        }
        if (chosen) Glyph("check", 18.dp, look.text)
    }
    for (act in row.optJSONArray("acts").objects()) Tap(kit, act, 18.dp)
}

@Composable
private fun Framed(kit: Kit, content: @Composable () -> Unit) = Box(Modifier.fillMaxWidth().background(kit.look.field, rounded(24.dp)).edged(kit.look, 24.dp)) { content() }

@Composable
private fun Rename(kit: Kit, rename: JSONObject) = Column(Modifier.fillMaxWidth(), Arrangement.spacedBy(8.dp)) {
    val focus = remember { FocusRequester() }
    var value by remember { mutableStateOf(rename.getString("text").let { TextFieldValue(it, TextRange(0, it.length)) }) }
    var settled by remember { mutableStateOf(rename.getString("text")) }
    val save = {
        settled = value.text
        kit.doing.send(rename.getJSONObject("call"), "text" to value.text)
    }
    val cancel = {
        settled = value.text
        kit.back()
    }
    DisposableEffect(Unit) { onDispose { if (value.text != settled) save() } }
    LaunchedEffect(Unit) { focus.requestFocus() }
    Label(rename.getString("title"), 16f, kit.look.text, Modifier.padding(start = 8.dp).semantics { heading() }, FontWeight.SemiBold)
    Framed(kit) { Entry(kit, value, rename.getString("label"), 1, Modifier.focusRequester(focus), save) { value = it } }
    rename.words("error")?.let { Wrong(it, kit.look) }
    Row(Modifier.fillMaxWidth(), Arrangement.spacedBy(10.dp)) {
        for ((label, act) in listOf("Cancel" to cancel, "Save" to save)) Box(
            Modifier.weight(1f).heightIn(min = TOUCH).background(kit.look.field, rounded(24.dp)).edged(kit.look, 24.dp).control(kit.look, 24.dp, null, press = act),
            Alignment.Center,
        ) { Label(label, 16f, kit.look.text, weight = if (label == "Save") FontWeight.SemiBold else FontWeight.Medium) }
    }
}

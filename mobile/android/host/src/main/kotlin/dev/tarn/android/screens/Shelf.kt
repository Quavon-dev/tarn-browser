// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

package dev.tarn.android.screens

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.WindowInsetsSides
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.only
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.Image
import androidx.compose.foundation.text.BasicText
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.input.pointer.PointerEventPass
import androidx.compose.ui.input.pointer.PointerKeyboardModifiers
import androidx.compose.ui.input.pointer.isCtrlPressed
import androidx.compose.ui.input.pointer.isMetaPressed
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalWindowInfo
import androidx.compose.ui.semantics.ProgressBarRangeInfo
import androidx.compose.ui.semantics.paneTitle
import androidx.compose.ui.semantics.progressBarRangeInfo
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import dev.tarn.android.glass.rounded
import dev.tarn.android.phone.LocalPictures
import dev.tarn.android.phone.Pictures
import dev.tarn.android.settings.Field
import dev.tarn.android.settings.Glyph
import dev.tarn.android.settings.Grouped
import dev.tarn.android.settings.Heading
import dev.tarn.android.settings.LocalLook
import dev.tarn.android.settings.Look
import dev.tarn.android.settings.Push
import dev.tarn.android.settings.Small
import dev.tarn.android.settings.Words
import dev.tarn.android.settings.beneath
import dev.tarn.android.settings.objects
import dev.tarn.android.settings.pressed
import dev.tarn.android.settings.words
import dev.tarn.android.settings.written
import dev.tarn.android.shell.Core
import org.json.JSONObject

internal val READABLE = 720.dp

/** What a full-window screen lies on, no wider than [most]: its colours, its insets and what its acts ask. */
@Composable
internal fun Ground(core: Core, title: String, doing: Doing, most: Dp = READABLE, content: @Composable () -> Unit) {
    val theme by core.part("theme")
    val look = remember(theme) { Look(theme) }
    val pictures = remember(core) { Pictures(core) }
    CompositionLocalProvider(LocalLook provides look, LocalPictures provides pictures) {
        Box(
            Modifier.fillMaxSize().background(look.page).windowInsetsPadding(WindowInsets.safeDrawing.only(WindowInsetsSides.Horizontal + WindowInsetsSides.Top)).imePadding().semantics { paneTitle = title },
            Alignment.TopCenter,
        ) { Column(Modifier.widthIn(max = most).fillMaxSize()) { content() } }
    }
    Asking(core, doing)
}

/** Downloads, history, bookmarks, the reading list or what Find in Tabs found, as the core lists it. */
@Composable
internal fun Shelf(core: Core, panel: JSONObject, open: (String) -> Unit, close: () -> Unit) {
    val prompts by core.part("prompts")
    val doing = remember(core) { Doing(core, open) }
    val title = panel.getString("title")
    val up = panel.optJSONObject("up")
    val sections = panel.objects("sections")
    BackHandler(up != null && prompts.isNull("card")) { up?.let(core::call) }
    val naming = sections.flatMap { it.objects("rows") }.firstOrNull { it.optBoolean("renaming") }
    LaunchedEffect(naming?.getString("key")) { naming?.objects("acts")?.firstOrNull { it.has("form") }?.let(doing::run) }
    Ground(core, title, doing) {
        val look = LocalLook.current
        Row(Modifier.fillMaxWidth().padding(start = if (up == null) 16.dp else 4.dp, end = 16.dp, top = 6.dp, bottom = 6.dp), verticalAlignment = Alignment.CenterVertically) {
            if (up != null) Small("chevron-left", "Back") { core.call(up) }
            Heading(title, 28f, Modifier.weight(1f))
            Push("Done", press = close)
        }
        panel.optJSONObject("search")?.let { search ->
            key(panel.getString("id")) {
                val field = JSONObject().put("label", search.getString("hint")).put("hint", search.getString("hint")).put("value", search.getString("text"))
                Field(field, Modifier.padding(horizontal = 16.dp).padding(bottom = 12.dp)) { core.call("panelText", "text" to it) }
            }
        }
        val list = remember(panel.getString("id"), title) { LazyListState() }
        LazyColumn(Modifier.fillMaxSize(), list, PaddingValues(start = 16.dp, end = 16.dp, bottom = 24.dp + beneath())) {
            item("head") { Head(panel, doing) }
            sections.forEachIndexed { at, section ->
                item("title:$at") { Title(section, doing) }
                val rows = section.objects("rows")
                items(rows.size) { ix -> Grouped(ix == 0, ix == rows.lastIndex) { Entry(rows[ix], doing, panel.getString("id") == "bookmarks") } }
            }
            panel.words("empty")?.takeIf(String::isNotEmpty)?.let {
                item("empty") { Words(it, 15f, look.muted, Modifier.padding(horizontal = 4.dp, vertical = 16.dp)) }
            }
        }
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun Head(panel: JSONObject, doing: Doing) = Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
    panel.words("note")?.let { Words(it, 13.5f, LocalLook.current.muted, Modifier.padding(horizontal = 4.dp)) }
    val acts = panel.objects("acts")
    if (acts.isNotEmpty()) FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        for (act in acts) Push(act.getString("label"), enabled = act.optBoolean("enabled", true), danger = act.optBoolean("danger")) { doing.run(act) }
    }
}

@Composable
private fun Title(section: JSONObject, doing: Doing) {
    val title = section.getString("title")
    if (title.isEmpty()) return Box(Modifier.height(12.dp))
    Row(Modifier.fillMaxWidth().padding(start = 4.dp, top = 14.dp, bottom = 4.dp).heightIn(min = 36.dp), verticalAlignment = Alignment.CenterVertically) {
        Heading(title, 16f, Modifier.weight(1f))
        for (act in section.objects("acts")) Push(act.getString("label"), danger = act.optBoolean("danger")) { doing.run(act) }
    }
}

private fun PointerKeyboardModifiers.holds() = isCtrlPressed || isMetaPressed

/** A row with what it is, what it opens and at its end what can be done with it: more than one act, or one that cannot be undone, hides behind a button. */
@Composable
private fun Entry(row: JSONObject, doing: Doing, bookmarks: Boolean) {
    val look = LocalLook.current
    val window = LocalWindowInfo.current
    val call = row.optJSONObject("call")
    val stays = bookmarks && call?.getString("do") == "link"
    var touched by remember { mutableStateOf(false) }
    val keys = if (stays) Modifier.pointerInput(Unit) { awaitPointerEventScope { while (true) touched = awaitPointerEvent(PointerEventPass.Initial).keyboardModifiers.holds() } } else Modifier
    val acts = row.objects("acts")
    val label = row.getString("label")
    val held = row.optBoolean("held")
    val alarm = if (held || row.optBoolean("failed")) look.warning else null
    val status = row.words("status")
    Row(Modifier.fillMaxWidth().then(if (held) Modifier.background(look.sheet) else Modifier).padding(end = 4.dp), verticalAlignment = Alignment.CenterVertically) {
        Row(
            Modifier.weight(1f).then(keys).then(if (call == null) Modifier.semantics(true) {} else Modifier.pressed {
                if (stays && (touched || window.keyboardModifiers.holds())) doing.send(call, "stays" to true) else doing.send(call)
                touched = false
            }).heightIn(min = 60.dp).padding(start = 16.dp, end = 8.dp, top = 10.dp, bottom = 10.dp),
            Arrangement.spacedBy(14.dp),
            Alignment.CenterVertically,
        ) {
            Box(Modifier.size(28.dp), Alignment.Center) {
                val icon = LocalPictures.current.named(row.words("icon"))
                if (icon != null) Image(icon, null, Modifier.size(26.dp).clip(rounded(7.dp))) else Glyph(row.getString("glyph"), 21.dp, alarm ?: look.muted)
            }
            Column(Modifier.weight(1f), Arrangement.spacedBy(2.dp)) {
                Words(label, 16f, if (held) look.sheetText else look.text, lines = 2)
                val detail = row.getString("detail")
                val quiet = if (held) look.sheetMuted else look.muted
                if (detail.isNotEmpty() || status != null) BasicText(
                    buildAnnotatedString {
                        if (detail.isNotEmpty()) append(if (status == null) detail else "$detail \u00b7 ")
                        if (status != null) withStyle(SpanStyle(alarm ?: quiet)) { append(status) }
                    },
                    style = written(if (status == null && alarm != null) alarm else quiet, 13.5f),
                    maxLines = if (alarm != null) Int.MAX_VALUE else 2,
                    overflow = TextOverflow.Ellipsis,
                )
                if (!row.isNull("share")) Progress(row.getDouble("share").toFloat())
            }
        }
        if (acts.size == 1 || row.has("share") && acts.size == 2) for (act in acts) Small(act.getString("glyph"), "${act.getString("label")}, $label") { doing.run(act) }
        else if (acts.isNotEmpty()) Small("ellipsis", row.getString("more")) { doing.menu = JSONObject().put("title", label).put("acts", row.getJSONArray("acts")) }
    }
}

@Composable
private fun Progress(share: Float) {
    val look = LocalLook.current
    val shape = rounded(2.dp)
    Box(Modifier.padding(top = 5.dp).fillMaxWidth().height(4.dp).background(look.control, shape).semantics { progressBarRangeInfo = ProgressBarRangeInfo(share, 0f..1f) }) {
        Box(Modifier.fillMaxWidth(share).height(4.dp).background(look.accentText, shape))
    }
}

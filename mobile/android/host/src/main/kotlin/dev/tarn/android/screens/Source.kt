// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

package dev.tarn.android.screens

import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.text.BasicText
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextDirection
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.tarn.android.phone.SiteName
import dev.tarn.android.settings.Heading
import dev.tarn.android.settings.LocalLook
import dev.tarn.android.settings.Push
import dev.tarn.android.settings.Words
import dev.tarn.android.settings.beneath
import dev.tarn.android.settings.words
import dev.tarn.android.shell.Core
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import org.json.JSONObject

/** What of a line is laid out at once: a page may come as a single one. */
private const val PIECE = 2000

/** The lines of [text], a longer one in parts of up to [most] characters that never part a surrogate pair. */
internal fun pieces(text: String, most: Int): List<String> = text.lines().flatMap { line ->
    if (line.length <= most) return@flatMap listOf(line)
    buildList {
        var from = 0
        while (from < line.length) {
            val end = minOf(from + most, line.length).let { if (it < line.length && line[it - 1].isHighSurrogate() && line[it].isLowSurrogate()) it - 1 else it }
            add(line.substring(from, end))
            from = end
        }
    }
}

/** Gives the page's markup part by part to [add], with a [rest] after each, so that a long one holds nothing up. */
internal suspend fun parts(core: Core, add: (List<String>) -> Unit, rest: suspend () -> Unit) {
    var from: Any? = 0
    while (from != null) {
        val part = core.call("sourceText", "from" to from) as? JSONObject ?: return
        add(pieces(part.getString("text"), PIECE))
        from = part.opt("next").takeUnless { it == JSONObject.NULL }
        rest()
    }
}

/** The markup of the page in front. */
@Composable
internal fun Source(core: Core, panel: JSONObject, close: () -> Unit) {
    val title = panel.getString("title")
    val lines = remember(core) { mutableStateListOf<String>() }
    LaunchedEffect(lines) { parts(core, lines::addAll) { withFrameNanos {} } }
    Ground(core, title, remember(core) { Doing(core) {} }) {
        val look = LocalLook.current
        Row(Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 6.dp), verticalAlignment = Alignment.CenterVertically) {
            Column(Modifier.weight(1f)) {
                Heading(title, 28f)
                panel.words("host")?.let { SiteName(it, 13.5f, look.muted) }
            }
            Push("Done", press = close)
        }
        Lines(lines, look.text, PaddingValues(start = 16.dp, end = 16.dp, top = 8.dp, bottom = 24.dp + beneath()))
    }
}

/** Text of any length to read and select. */
@Composable
internal fun Lines(text: String, ink: Color, around: PaddingValues) {
    val lines by produceState(emptyList<String>(), text) { value = withContext(Dispatchers.Default) { pieces(text, PIECE) } }
    Lines(lines, ink, around)
}

@Composable
private fun Lines(lines: List<String>, ink: Color, around: PaddingValues) {
    SelectionContainer {
        LazyColumn(Modifier.fillMaxSize(), contentPadding = around) {
            items(lines.size) { BasicText(lines[it], Modifier.fillMaxWidth(), TextStyle(ink, 13.sp, fontFamily = FontFamily.Monospace, lineHeight = 19.sp, textAlign = TextAlign.Left, textDirection = TextDirection.Ltr)) }
        }
    }
}

// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

package dev.tarn.android.screens

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.text.BasicText
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.tarn.android.settings.LocalLook
import dev.tarn.android.settings.Push
import dev.tarn.android.settings.Small
import dev.tarn.android.settings.TOUCH
import dev.tarn.android.settings.Words
import dev.tarn.android.settings.beneath
import dev.tarn.android.settings.objects
import dev.tarn.android.settings.pressed
import dev.tarn.android.settings.words
import dev.tarn.android.settings.written
import dev.tarn.android.shell.Core
import org.json.JSONObject

private const val BODY = 18f
private const val STEP = 2f

/** The page's article on its own, with the size of its text and Read Aloud. */
@OptIn(ExperimentalLayoutApi::class)
@Composable
internal fun Reader(core: Core, panel: JSONObject, close: () -> Unit) {
    val article = panel.optJSONObject("article") ?: return
    val doing = remember(core) { Doing(core) {} }
    val title = article.words("title").orEmpty()
    val body = BODY + STEP * panel.getInt("size")
    val list = remember { LazyListState() }
    Ground(core, "Reader", doing) {
        val look = LocalLook.current
        Row(Modifier.fillMaxWidth().padding(start = 8.dp, end = 16.dp, top = 6.dp, bottom = 6.dp), verticalAlignment = Alignment.CenterVertically) {
            for ((name, size) in listOf("smaller" to 15f, "larger" to 22f)) {
                val act = panel.getJSONObject(name)
                val on = act.getBoolean("enabled")
                Box(Modifier.size(TOUCH).alpha(if (on) 1f else 0.4f).semantics { contentDescription = act.getString("label") }.pressed(on, CircleShape) { doing.run(act) }, Alignment.Center) {
                    Words("A", size, look.text, Modifier.clearAndSetSemantics {}, FontWeight.Medium)
                }
            }
            val save = panel.getJSONObject("save")
            Small("bookmark", save.getString("label")) { doing.run(save) }
            Box(Modifier.weight(1f))
            Push("Done", press = close)
        }
        LazyColumn(Modifier.fillMaxSize(), list, PaddingValues(start = 24.dp, end = 24.dp, top = 8.dp, bottom = 32.dp + beneath())) {
            item {
                Column(Modifier.padding(bottom = 18.dp), Arrangement.spacedBy(8.dp)) {
                    BasicText(title, Modifier.semantics { heading() }, written(look.text, body * 1.6f, FontWeight.Bold).copy(lineHeight = (body * 1.95f).sp))
                    article.words("byline")?.takeIf(String::isNotEmpty)?.let { Words(it, 15f, look.muted) }
                    FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) { for (act in panel.objects("speech")) Push(act.getString("label")) { doing.run(act) } }
                }
            }
            val blocks = article.objects("blocks")
            items(blocks.size) { at ->
                val block = blocks[at]
                if (block.getBoolean("heading")) BasicText(block.getString("text"), Modifier.padding(top = 14.dp, bottom = 8.dp).semantics { heading() }, written(look.text, body * 1.2f, FontWeight.SemiBold).copy(lineHeight = (body * 1.5f).sp))
                else BasicText(block.getString("text"), Modifier.padding(bottom = 18.dp), written(look.text, body).copy(lineHeight = (body * 1.55f).sp))
            }
        }
    }
}

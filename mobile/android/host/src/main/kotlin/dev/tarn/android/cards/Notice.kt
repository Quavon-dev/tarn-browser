// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

package dev.tarn.android.cards

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.Box
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import dev.tarn.android.shell.Core
import kotlinx.coroutines.delay
import org.json.JSONObject

private val TONES = mapOf("info" to "info", "undo" to "info", "success" to "shield-check", "warning" to "triangle-alert")

@Composable
internal fun Notice(core: Core, notice: JSONObject, look: Look) {
    val text = notice.getString("text")
    LaunchedEffect(notice.get("id"), notice.isNull("ms")) {
        if (notice.isNull("ms")) return@LaunchedEffect
        delay(notice.getLong("ms"))
        core.call("notice", "act" to "dismiss", "text" to text)
    }
    Strip(text, look.tint(if (notice.getString("tone") == "warning") "warning" else "muted"), TONES[notice.getString("tone")] ?: "info", notice.list("actions"), core, look, notice.get("id")) {
        core.call("notice", "act" to "dismiss", "text" to text)
    }
}

@Composable
internal fun Trouble(core: Core, trouble: JSONObject, look: Look) =
    Strip(trouble.getString("text"), look.warning, "triangle-alert", trouble.list("buttons"), core, look, trouble.toString(), null)

@Composable
private fun Strip(text: String, tint: Color, glyph: String, buttons: List<JSONObject>, core: Core, look: Look, about: Any?, dismiss: (() -> Unit)?) = key(text) {
    Surface(core, null, look, look.surface, about, 12.dp) { wait ->
        Row(horizontalArrangement = Arrangement.spacedBy(12.dp), verticalAlignment = Alignment.CenterVertically) {
            Tile(glyph, tint, look, 40.dp)
            Words(text, 15.5f, look.text, Modifier.weight(1f).semantics { liveRegion = LiveRegionMode.Polite })
            if (dismiss != null) Box(Modifier.size(TOUCH).semantics { contentDescription = "Dismiss" }.pressable(look, TOUCH / 2, press = dismiss), Alignment.Center) { Glyph("close", 20.dp, look.muted) }
        }
        if (buttons.isNotEmpty()) Answers { for (button in buttons) Act(core, button, look, wait) }
    }
}

@Composable
private fun Act(core: Core, button: JSONObject, look: Look, wait: Wait) {
    val waits = button.optLong("waits")
    val prompts by core.part("prompts")
    val ready = wait.ready(waits)
    Pill(button.getString("label"), look, Modifier.waiting(prompts, ready), button.optBoolean("main"), ready) {
        if (wait.guard.open(waits)) answer(core, button.getJSONObject("call"))
    }
}

@Composable
internal fun HeldDownloads(core: Core, all: List<JSONObject>, look: Look) =
    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        for (held in all) key(held.getString("id")) {
            Surface(core, held.getString("name"), look, look.panel("warning"), held.toString()) { wait ->
                Head("triangle-alert", look.danger, held.getString("name"), null, look)
                Words(held.getString("note"), 16f, look.muted)
                Answers { for (button in held.list("buttons")) Act(core, button, look, wait) }
            }
        }
    }

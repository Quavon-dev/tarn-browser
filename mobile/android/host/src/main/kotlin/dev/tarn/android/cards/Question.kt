// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

package dev.tarn.android.cards

import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.ScrollState
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.input.TextFieldState
import androidx.compose.foundation.text.input.clearText
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextDirection
import androidx.compose.ui.unit.dp
import dev.tarn.android.shell.Core
import org.json.JSONObject

@Composable
internal fun Question(core: Core, card: JSONObject, look: Look, wait: Wait) {
    val fields = card.list("fields")
    // Never a saveable state: Android would keep a typed password outside Tarn's folder.
    val typed = remember { fields.associate { it.getString("name") to TextFieldState(it.optString("value")) } }
    DisposableEffect(Unit) { onDispose { typed.values.forEach { it.forget() } } }
    val lasts = card.getBoolean("lasts")
    var always by remember { mutableStateOf(false) }
    val buttons = card.list("buttons")
    val longest = buttons.maxOfOrNull { it.getLong("waits") } ?: 0
    fun waits(button: JSONObject) = if (always) longest else button.getLong("waits")
    val press = { button: JSONObject ->
        if (wait.guard.open(waits(button))) answer(core, button.getJSONObject("call"), typed.mapValues { it.value.text.toString() }, if (lasts) always else null)
    }
    Head(card.getString("glyph"), look.tint(card.getString("tint")), card.getString("title"), card.words("site"), look, card.getString("spoken"))
    for (line in card.list("lines")) Said(line.getString("style"), line.getString("text"), look)
    if (fields.isNotEmpty()) Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
        for ((at, field) in fields.withIndex()) Entry(field.getString("label"), typed.getValue(field.getString("name")), field.getBoolean("secret"), at == fields.lastIndex, look) {
            buttons.lastOrNull { it.getBoolean("main") }?.let(press)
        }
    }
    if (lasts) Segments(listOf(Choice("This Time", !always) { always = false }, Choice("Always", always) { always = true }), look)
    val prompts by core.part("prompts")
    Answers {
        for (button in buttons) {
            val ready = wait.ready(waits(button))
            Pill(button.getString("label"), look, Modifier.waiting(prompts, ready), button.getBoolean("main"), ready) { press(button) }
        }
    }
    card.optJSONObject("details")?.let { details ->
        Certificates(core, details, look)
        details.optJSONObject("go")?.let { go ->
            val ready = wait.ready(waits(go))
            Pill(go.getString("label"), look, Modifier.fillMaxWidth().waiting(prompts, ready), enabled = ready) { press(go) }
        }
    }
}

@OptIn(ExperimentalFoundationApi::class)
private fun TextFieldState.forget() {
    clearText()
    undoState.clearHistory()
}

@Composable
internal fun Head(glyph: String, tint: Color, title: String, site: String?, look: Look, spoken: String? = null) =
    Row(Modifier.fillMaxWidth().semantics(mergeDescendants = true) { heading(); spoken?.let { contentDescription = it } }, Arrangement.spacedBy(14.dp), Alignment.CenterVertically) {
        Tile(glyph, tint, look)
        Column(Modifier.weight(1f), Arrangement.spacedBy(2.dp)) {
            Words(title, 20f, look.text, weight = FontWeight.SemiBold)
            if (site != null) Words(site, 15f, look.muted, direction = TextDirection.Ltr)
        }
    }

@Composable
private fun Said(style: String, text: String, look: Look) = when (style) {
    // The page's own words scroll, so the site's name and the answers stay in view.
    "page" -> Box(Modifier.heightIn(max = 200.dp).verticalScroll(remember { ScrollState(0) })) { Words(text, 16f, look.muted) }
    "warning" -> Words(text, 16f, look.warning)
    "note" -> Words(text, 13.5f, look.muted)
    else -> Words(text, 16f, look.muted)
}

@Composable
private fun Certificates(core: Core, details: JSONObject, look: Look) = Column(
    Modifier.fillMaxWidth().background(look.control, RoundedCornerShape(16.dp)).padding(14.dp),
    Arrangement.spacedBy(12.dp),
) {
    details.words("title")?.let { Words(it, 16f, look.text, weight = FontWeight.SemiBold) }
    for ((at, certificate) in details.list("certificates").withIndex()) {
        if (at > 0) Box(Modifier.fillMaxWidth().height(1.dp).background(look.hairline))
        Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
            Words(certificate.getString("subject"), 16f, look.text, weight = FontWeight.SemiBold)
            certificate.words("organization")?.let { Fact("Organization", it, look) }
            Fact("Issued by", certificate.getString("issuer"), look)
            Fact("Valid", certificate.getString("valid"), look)
            val names = certificate.getJSONArray("names").let { names -> List(names.length(), names::getString) }
            if (names.isNotEmpty()) Fact("Names", names.joinToString(", "), look)
            Fact("SHA-256", certificate.getString("fingerprint"), look)
            certificate.optJSONObject("copy")?.let { Pill("Copy SHA-256", look) { answer(core, it) } }
        }
    }
}

@Composable
private fun Fact(name: String, value: String, look: Look) = Column(Modifier.semantics(mergeDescendants = true) {}) {
    Words(name, 13.5f, look.muted)
    Words(value, 13.5f, look.text, direction = TextDirection.Ltr)
}

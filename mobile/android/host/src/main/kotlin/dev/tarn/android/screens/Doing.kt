// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

package dev.tarn.android.screens

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.platform.LocalSoftwareKeyboardController
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.TextFieldValue
import androidx.compose.ui.unit.dp
import dev.tarn.android.glass.rounded
import dev.tarn.android.phone.Field
import dev.tarn.android.phone.Look as PhoneLook
import dev.tarn.android.phone.look
import dev.tarn.android.settings.Glyph
import dev.tarn.android.settings.LocalLook
import dev.tarn.android.settings.Look
import dev.tarn.android.settings.Push
import dev.tarn.android.settings.Question
import dev.tarn.android.settings.Sheet
import dev.tarn.android.settings.TOUCH
import dev.tarn.android.settings.Words
import dev.tarn.android.settings.objects
import dev.tarn.android.settings.pressed
import dev.tarn.android.settings.words
import dev.tarn.android.shell.Core
import org.json.JSONObject

/** Carries out a screen's acts: what one opens, chooses or asks for comes first, then its call and what the core wants confirmed. */
internal class Doing(private val core: Core, private val open: (String) -> Unit) {
    class Asked(val question: JSONObject, val call: JSONObject)

    var menu by mutableStateOf<JSONObject?>(null)
    var form by mutableStateOf<JSONObject?>(null)
    var asked by mutableStateOf<Asked?>(null)
        private set

    fun run(act: JSONObject) {
        menu = null
        val opens = act.words("opens")
        when {
            opens != null -> open(opens)
            act.has("menu") -> menu = act.getJSONObject("menu")
            act.has("form") -> form = act
            else -> send(act.getJSONObject("call"))
        }
    }

    fun send(call: JSONObject, vararg more: Pair<String, Any>) {
        val whole = JSONObject(call.toString())
        for ((name, value) in more) whole.put(name, value)
        (core.call(whole) as? JSONObject)?.optJSONObject("confirm")?.let { asked = Asked(it, whole) }
    }

    fun answer(yes: Boolean) {
        val call = asked?.call ?: return
        asked = null
        if (yes) send(call, "confirmed" to true)
    }
}

/** What [doing] asks at the moment, over whatever shows. */
@Composable
internal fun Asking(core: Core, doing: Doing) {
    if (doing.menu == null && doing.form == null && doing.asked == null) return
    val theme = core.part("theme").value
    CompositionLocalProvider(LocalLook provides remember(theme) { Look(theme) }) {
        doing.menu?.let { menu -> Choose(menu.getString("title"), menu.words("detail"), menu.objects("acts"), { doing.menu = null }, doing::run) }
        doing.form?.let { Ask(it, look(theme), doing) }
        doing.asked?.let { Question(it.question, doing::answer) }
    }
}

@Composable
private fun Choose(title: String, detail: String?, acts: List<JSONObject>, close: () -> Unit, run: (JSONObject) -> Unit) = Sheet(close) {
    val look = LocalLook.current
    Words(title, 18f, look.sheetText, Modifier.padding(horizontal = 20.dp, vertical = 6.dp), FontWeight.SemiBold)
    detail?.let { Words(it, 15f, look.sheetMuted, Modifier.padding(horizontal = 20.dp).padding(bottom = 6.dp)) }
    for (act in acts) {
        val ink = if (act.optBoolean("danger")) look.danger else look.sheetText
        Row(Modifier.fillMaxWidth().pressed { run(act) }.heightIn(min = TOUCH).padding(horizontal = 20.dp, vertical = 10.dp), Arrangement.spacedBy(14.dp), Alignment.CenterVertically) {
            act.words("glyph")?.takeIf(String::isNotEmpty)?.let { Glyph(it, 20.dp, ink) }
            Words(act.getString("label"), 16f, ink, Modifier.weight(1f))
        }
    }
    if (acts.isNotEmpty() && acts.all { it.optBoolean("danger") }) Row(Modifier.fillMaxWidth().padding(horizontal = 20.dp, vertical = 6.dp), Arrangement.End) { Push("Cancel", sheet = true, press = close) }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun Ask(act: JSONObject, phone: PhoneLook, doing: Doing) {
    val form = act.getJSONObject("form")
    val close = { doing.form = null }
    val focus = remember { FocusRequester() }
    var text by remember(act) { mutableStateOf(form.words("value").orEmpty().let { TextFieldValue(it, TextRange(0, it.length)) }) }
    val save = {
        close()
        doing.send(act.getJSONObject("call"), "text" to text.text)
    }
    Sheet(close) {
        val own = LocalView.current
        val keyboard = LocalSoftwareKeyboardController.current
        LaunchedEffect(own) {
            focus.requestFocus()
            keyboard?.show()
        }
        val look = LocalLook.current
        Column(Modifier.padding(horizontal = 20.dp, vertical = 6.dp), Arrangement.spacedBy(12.dp)) {
            Words(act.getString("label"), 18f, look.sheetText, weight = FontWeight.SemiBold)
            Box(Modifier.background(look.sheetControl, rounded(12.dp)).heightIn(min = TOUCH).padding(horizontal = 14.dp, vertical = 12.dp), Alignment.CenterStart) {
                Field(text, { text = it }, phone.copy(text = look.sheetText, accent = look.accentText), Modifier.focusRequester(focus).semantics { contentDescription = form.getString("label") }, KeyboardType.Text, ImeAction.Done, done = save)
            }
            FlowRow(Modifier.fillMaxWidth(), Arrangement.spacedBy(8.dp, Alignment.End)) {
                Push("Cancel", sheet = true, press = close)
                Push("Save", main = true, sheet = true, press = save)
            }
        }
    }
}

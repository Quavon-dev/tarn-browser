// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

package dev.tarn.android.phone

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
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
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalSoftwareKeyboardController
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.TextFieldValue
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import dev.tarn.android.glass.Glass
import dev.tarn.android.glass.rounded
import dev.tarn.android.shell.PageStage

/** What the form asks for: a name, or what it [asks] instead, and, where [address] is not null, one. It keeps what was typed. [save] answers with what is wrong, or null. */
internal class Form(val title: String, name: String, address: String?, val from: Rect, val asks: String = "Name", val save: (String, String) -> String?) {
    val addressed = address != null
    var name by mutableStateOf(typed(name))
    var url by mutableStateOf(typed(address.orEmpty()))
    var wrong by mutableStateOf<String?>(null)

    private fun typed(text: String) = TextFieldValue(text, TextRange(text.length))
}

/** Adds or changes a quick link, or renames a favourite, growing out of the icon that was held. */
@Composable
internal fun LinkForm(stage: PageStage, state: PhoneState, form: Form, presence: Presence, near: Boolean = false, close: () -> Unit) {
    val look = state.look
    val glass = remember(look.card, look.light) { Glass.card(look.card, look.light) }
    val focus = remember { FocusRequester() }
    val address = remember { FocusRequester() }
    val keyboard = LocalSoftwareKeyboardController.current
    val save = {
        form.wrong = form.save(form.name.text, form.url.text)
        if (form.wrong == null) close()
    }
    LaunchedEffect(form) {
        focus.requestFocus()
        keyboard?.show()
    }
    val controls = (if (form.addressed) 206.dp else 148.dp) / maxOf(1f, LocalDensity.current.fontScale)
    Grown(stage, glass, form.title, form.from, 15.dp, 32.dp, presence, look.still, close, floating(controls + if (form.wrong == null) 24.dp else 66.dp, form.from.takeIf { near })) {
        Column(Modifier.verticalScroll(rememberScrollState()).padding(14.dp), Arrangement.spacedBy(10.dp)) {
            Label(form.title, 17f, look.text, Modifier.fillMaxWidth().padding(top = 4.dp).semantics { heading() }, FontWeight.SemiBold, TextAlign.Center)
            Entry(form.asks, form.name, { form.name = it }, state, Modifier.focusRequester(focus), KeyboardType.Text, form.addressed) { if (form.addressed) address.requestFocus() else save() }
            if (form.addressed) Entry("URL", form.url, { form.url = it }, state, Modifier.focusRequester(address), KeyboardType.Uri, false, save)
            form.wrong?.let { Wrong(it, look) }
            Row(Modifier.fillMaxWidth(), Arrangement.spacedBy(10.dp)) {
                for ((label, act) in listOf("Cancel" to close, "Save" to save)) {
                    Box(Modifier.weight(1f).heightIn(min = TOUCH).background(look.field, rounded(24.dp)).edged(look, 24.dp).control(look, 24.dp, null, press = act), Alignment.Center) {
                        Label(label, 16f, look.text, weight = if (label == "Save") FontWeight.SemiBold else FontWeight.Medium)
                    }
                }
            }
        }
    }
}

@Composable
private fun Entry(name: String, value: TextFieldValue, changed: (TextFieldValue) -> Unit, state: PhoneState, modifier: Modifier, type: KeyboardType, more: Boolean, done: () -> Unit) {
    val look = state.look
    Box(
        Modifier.fillMaxWidth().heightIn(min = TOUCH).background(look.field, rounded(24.dp)).edged(look, 24.dp).padding(horizontal = 16.dp),
        Alignment.CenterStart,
    ) {
        if (value.text.isEmpty()) Label(name, 17f, look.muted)
        Field(value, changed, look, modifier.semantics { contentDescription = name }, type, if (more) ImeAction.Next else ImeAction.Done, done = done)
    }
}

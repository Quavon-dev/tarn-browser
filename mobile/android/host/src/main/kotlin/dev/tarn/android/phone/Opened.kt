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
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import dev.tarn.android.glass.Glass
import dev.tarn.android.glass.rounded
import dev.tarn.android.shell.Core
import dev.tarn.android.shell.PageStage
import org.json.JSONObject

/** What the core wants confirmed before it carries out [call]. */
internal class Asked(val words: JSONObject, val from: Rect, val call: JSONObject)

/** The menu, form and question that are open, which stay as the window changes between a phone's and a tablet's; a menu only the one of them has closes. */
internal class Open {
    var held by mutableStateOf<Menu?>(null)
    var form by mutableStateOf<Form?>(null)
    var asked by mutableStateOf<Asked?>(null)
}

/** How far each of them has grown. */
internal class Opening(val menu: Presence, val form: Presence, val asked: Presence) {
    val visible get() = menu.visible || form.visible || asked.visible
}

@Composable
internal fun opening(open: Open, still: Boolean): Opening {
    LaunchedEffect(open) { open.held = open.held?.again() }
    return Opening(presence(open.held != null, still), presence(open.form != null, still), presence(open.asked != null, still))
}

/** Runs [act] whenever one of [keys] changes, but not for those it starts with. */
@Composable
internal fun Changed(vararg keys: Any?, act: () -> Unit) {
    val before = remember { mutableListOf(*keys) }
    LaunchedEffect(*keys) {
        if (before == keys.asList()) return@LaunchedEffect
        before.clear()
        before.addAll(keys)
        act()
    }
}

@Composable
internal fun Opened(core: Core, stage: PageStage, state: PhoneState, open: Open, opening: Opening, near: Boolean, closed: () -> Unit = {}) {
    val look = state.look
    if (opening.menu.visible) {
        var shown by remember { mutableStateOf(open.held) }
        open.held?.let { shown = it }
        shown?.let { menu -> LinkMenu(stage, look, menu.name, menu.items, opening.menu, menu.from, menu.corner, { open.held = null }, near) { id ->
            open.held = null
            menu.choose(id)?.let { open.form = it }
        } }
    }
    if (opening.form.visible) {
        var shown by remember { mutableStateOf(open.form) }
        open.form?.let { shown = it }
        shown?.let { LinkForm(stage, state, it, opening.form, near) {
            open.form = null
            closed()
        } }
    }
    if (opening.asked.visible) {
        var shown by remember { mutableStateOf(open.asked) }
        open.asked?.let { shown = it }
        shown?.let { Confirm(stage, look, it, opening.asked, near, { open.asked = null }) { core.call(JSONObject(it.call.toString()).put("confirmed", true)) } }
    }
}

/** The core's question before something is deleted. Leaving it is the safe answer. */
@Composable
private fun Confirm(stage: PageStage, look: Look, asked: Asked, presence: Presence, near: Boolean, close: () -> Unit, act: () -> Unit) {
    val glass = remember(look.address, look.light) { Glass.card(look.address, look.light) }
    Grown(stage, glass, asked.words.getString("title"), asked.from, 15.dp, 22.dp, presence, look.still, close, floating(158.dp, asked.from.takeIf { near })) {
        Column(Modifier.verticalScroll(rememberScrollState()).padding(18.dp), Arrangement.spacedBy(10.dp)) {
            Label(asked.words.getString("title"), 18f, look.addressText, Modifier.semantics { heading() }, FontWeight.SemiBold, lines = 3, family = null)
            Label(asked.words.getString("detail"), 15f, look.addressText, lines = 6, family = null)
            Row(Modifier.fillMaxWidth().padding(top = 6.dp), Arrangement.spacedBy(10.dp)) {
                for ((label, does) in listOf("Cancel" to {}, asked.words.getString("act") to act)) Box(
                    Modifier.weight(1f).heightIn(min = TOUCH).background(look.addressText.copy(alpha = 0.08f), rounded(24.dp)).control(look, 24.dp, null) {
                        close()
                        does()
                    },
                    Alignment.Center,
                ) { Label(label, 16f, if (label == "Cancel") look.addressText else look.error, weight = FontWeight.Medium, family = null) }
            }
        }
    }
}

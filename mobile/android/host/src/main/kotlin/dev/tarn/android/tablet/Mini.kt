// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

package dev.tarn.android.tablet

import android.view.View
import androidx.activity.ComponentActivity
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.ComposeView
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import dev.tarn.android.phone.Icon
import dev.tarn.android.phone.Icons
import dev.tarn.android.phone.Label
import dev.tarn.android.phone.Look
import dev.tarn.android.phone.SiteName
import dev.tarn.android.phone.TOUCH
import dev.tarn.android.phone.control
import dev.tarn.android.phone.look
import dev.tarn.android.shell.Core

/** What the mini window names its page. */
class MiniHead {
    var title by mutableStateOf("")
    var site by mutableStateOf("")
    var warning by mutableStateOf<String?>(null)
}

/** The bar of the mini window: its page's title and site on the opaque fill of security information, and the ways out. */
fun miniHeader(activity: ComponentActivity, core: Core, head: MiniHead, open: Runnable, close: Runnable): View = ComposeView(activity).apply {
    setContent {
        val theme by core.part("theme")
        if (theme.length() > 0) Head(look(theme), head, open::run, close::run)
    }
}

@Composable
private fun Head(look: Look, head: MiniHead, open: () -> Unit, close: () -> Unit) {
    val ink = if (head.warning != null) look.notSecure else look.addressText
    Row(Modifier.fillMaxWidth().background(look.addressSolid).padding(start = 18.dp, end = 6.dp, top = 6.dp, bottom = 6.dp), Arrangement.spacedBy(6.dp), Alignment.CenterVertically) {
        Column(Modifier.weight(1f).semantics(true) { heading() }) {
            Name(head.title, 16f, look.addressText, strong = true, family = null)
            Row(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalAlignment = Alignment.CenterVertically) {
                if (head.warning != null) Icon(Icons.SHIELD_WARNING, 15.dp, ink)
                SiteName(head.site, 13f, ink, Modifier.weight(1f, false).semantics { head.warning?.let { contentDescription = "$it, ${head.site}" } })
            }
        }
        Box(Modifier.heightIn(min = TOUCH).control(look, 24.dp, null, press = open), Alignment.Center) {
            Label("Open in Tarn", 15f, look.addressText, Modifier.background(look.addressText.copy(alpha = 0.08f), CircleShape).padding(horizontal = 16.dp, vertical = 9.dp), FontWeight.Medium)
        }
        Tool("close", "Close", look, ink = look.addressText, press = close)
    }
}

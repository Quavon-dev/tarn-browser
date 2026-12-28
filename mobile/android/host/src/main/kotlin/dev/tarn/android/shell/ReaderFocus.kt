// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

package dev.tarn.android.shell

import android.view.View
import android.view.ViewGroup
import android.view.accessibility.AccessibilityNodeInfo
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.remember
import androidx.compose.runtime.snapshots.Snapshot
import androidx.compose.ui.Modifier
import androidx.compose.ui.node.RootForTest
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.semantics.SemanticsNode
import androidx.compose.ui.semantics.SemanticsPropertyKey
import androidx.compose.ui.semantics.getAllSemanticsNodes
import androidx.compose.ui.semantics.semantics
import kotlinx.coroutines.delay

/** A page that knows what a screen reader stands on in it: what returns there, or null while it is elsewhere. */
interface ReaderPlace {
    fun readerPlace(): Runnable?
}

/** How long a screen reader looks for a place of its own once something has closed, in milliseconds. */
private const val SETTLES = 400L

/** How often it is taken where it starts: a pane that closes at the same time makes it look for a place again. */
private const val LOOKS = 3

/** Returns a screen reader to what it stood on before something of a higher [level] opened over it. */
@Composable
internal fun ReturnsReader(core: Core, pages: View, level: Int) {
    val chrome = LocalView.current
    val kept = remember { Kept() }
    val back = remember(level) { Snapshot.withoutReadObservation { kept.at(level) { if (core.assisted) chrome.place() ?: pages.place()?.let { onlyIn(core.tab(), core::tab, it) } else null } } }
    LaunchedEffect(level) {
        if (back == null) return@LaunchedEffect
        delay(SETTLES)
        back.run()
    }
}

private val Starts = SemanticsPropertyKey<Unit>("Starts")

internal fun Modifier.startsReader() = semantics { this[Starts] = Unit }

/** Takes a screen reader to what [startsReader] marks. In a new pane it looks for what comes first or what it last stood on, such as a notice from before. */
@Composable
internal fun StartsReader(core: Core) {
    val chrome = LocalView.current as? RootForTest
    LaunchedEffect(Unit) {
        if (!core.assisted) return@LaunchedEffect
        repeat(LOOKS) {
            delay(SETTLES)
            chrome?.semanticsOwner?.getAllSemanticsNodes(true)?.firstOrNull { Starts in it.config }?.let((chrome as View)::stand)
        }
    }
}

private fun Core.tab() = part("page").value.optString("tab")

/** [back] while [now] still names [tab]: the page of another one has no such place. */
internal fun onlyIn(tab: String, now: () -> String, back: Runnable) = Runnable { if (now() == tab) back.run() }

/** The places under each open level. */
internal class Kept {
    private val under = HashMap<Int, Runnable>()
    private var level = 0

    /** Keeps the place [here] when [next] is higher, and gives the one kept there when it is lower. */
    fun at(next: Int, here: () -> Runnable?): Runnable? {
        val back = if (next < level) under[next] else null
        if (next > level) here()?.let { under[level] = it }
        under.keys.removeAll { it >= next }
        level = next
        return back
    }
}

private fun View.place(): Runnable? = when (this) {
    is RootForTest -> semanticsOwner.getAllSemanticsNodes(true).firstOrNull { accessibilityNodeProvider?.createAccessibilityNodeInfo(it.id)?.isAccessibilityFocused == true }
        ?.let { Runnable { stand(it) } }
    is ReaderPlace -> readerPlace()
    is ViewGroup -> (0 until childCount).firstNotNullOfOrNull { getChildAt(it).place() }
    else -> null
}

private fun View.stand(on: SemanticsNode) {
    accessibilityNodeProvider?.performAction(on.id, AccessibilityNodeInfo.ACTION_ACCESSIBILITY_FOCUS, null)
}

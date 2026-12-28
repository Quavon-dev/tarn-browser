// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

package dev.tarn.android.cards

import android.os.SystemClock
import android.view.MotionEvent
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.ScrollState
import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.absolutePadding
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.displayCutout
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.ime
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.systemBars
import androidx.compose.foundation.layout.union
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.Alignment
import androidx.compose.ui.ExperimentalComposeUiApi
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.CompositingStrategy
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.pointer.PointerEventPass
import androidx.compose.ui.input.pointer.motionEventSpy
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.boundsInWindow
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.platform.LocalWindowInfo
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.onClick
import androidx.compose.ui.semantics.paneTitle
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.max
import dev.tarn.android.glass.rounded
import dev.tarn.android.phone.part
import dev.tarn.android.phone.presence
import dev.tarn.android.shell.Core
import kotlinx.coroutines.delay
import org.json.JSONObject

private val RISES = 28.dp
private val STANDS_IN = setOf("certificate", "https", "blocked")

/**
 * Whatever the core asks or warns of, over the whole window. [room] is what the bar hides; a card
 * stays clear of it, of the system's bars and of the keyboard. Only a card itself, and the page a
 * warning replaces, takes touches. While the site card is open [site] closes it and [show] goes to another screen; it takes the place
 * of a warning, which sends the user there, and stays below a question. That a page did not load is
 * said only where [plain], with nothing open over the page. A notice that stays until it is dismissed waits while a [menu] is open. [aside] is how far a swipe has moved the
 * page and what stands in for it or tells of it to the right, null while the next page comes in.
 */
@Composable
fun Cards(core: Core, room: PaddingValues, pane: PaddingValues, corner: Dp, show: (String) -> Unit, site: (() -> Unit)?, plain: Boolean, menu: Boolean, aside: () -> Float?) {
    val theme by core.part("theme")
    val prompts by core.part("prompts")
    val page by core.part("page")
    if (theme.length() == 0) return
    val look = remember(theme) { Look(theme) }
    val gone by remember(aside) { derivedStateOf { aside() == null } }
    val card = prompts.optJSONObject("card")?.takeUnless { gone && it.standsIn() }
    val notice = prompts.optJSONObject("notice")?.takeUnless { menu && it.isNull("ms") }
    val still = theme.getBoolean("reduceMotion")
    Box(Modifier.fillMaxSize()) {
        val replaces = card != null && card.standsIn()
        val open = site != null && page.optJSONObject("site") != null
        if (!replaces) Leaving(site, still) { SiteCard(core, room, show, it) }
        if (card != null) {
            Box(Modifier.fillMaxSize().then(if (replaces) Modifier.follows(aside).padding(pane).background(look.ground, rounded(corner)) else Modifier).modal())
        }
        if (replaces) {
            BackHandler(open) { site?.invoke() }
            Leaving(site, still) { SiteCard(core, room, show, it) }
        }
        val held = prompts.list("held")
        val own = replaces || card == null && plain && !gone && !(page.isNull("error") && page.isNull("hung"))
        var inside by remember { mutableStateOf(own) }
        if (own || card != null || notice != null || held.isNotEmpty()) inside = own
        Place(if (inside) pane else room, Alignment.BottomCenter) {
            for (name in listOf("error", "hung")) Leaving(page.optJSONObject(name).takeIf { plain && card == null && !gone }, still || gone) { Box(Modifier.follows(aside)) { Trouble(core, it, look) } }
            Leaving(held.takeIf { card == null && it.isNotEmpty() }, still) { HeldDownloads(core, it, look) }
            Leaving(notice, still) { Notice(core, it, look) }
            Leaving(card.takeIf { !(replaces && open) }, still || gone) {
                val fill = look.panel(if (it.getBoolean("alarms")) "warning" else "question")
                Box(if (it.standsIn()) Modifier.follows(aside) else Modifier) {
                    Surface(core, it.getString("title"), look, fill, listOf(it.toString(), notice?.toString())) { guard -> key(it.getString("id")) { Question(core, it, look, guard) } }
                }
            }
        }
    }
}

internal fun JSONObject.standsIn() = getString("kind") in STANDS_IN

private fun Modifier.follows(aside: () -> Float?) = graphicsLayer { translationX = aside() ?: 0f }

internal val LocalLeaving = staticCompositionLocalOf { false }

/** Shows [now], and once that is gone what it last was until its card has left; at once where nothing [still] moves. */
@Composable
private fun <T : Any> Leaving(now: T?, still: Boolean, content: @Composable (T) -> Unit) {
    val presence = presence(now != null, still)
    var last by remember { mutableStateOf(now) }
    if (now != null || still || !presence.visible) last = now
    last?.let { CompositionLocalProvider(LocalLeaving provides (now == null)) { content(it) } }
}

/** Takes every touch before what lies in it does, and says nothing. */
private fun Modifier.gone() = clearAndSetSemantics {}.pointerInput(Unit) {
    awaitPointerEventScope { while (true) awaitPointerEvent(PointerEventPass.Initial).changes.forEach { it.consume() } }
}

@Composable
internal fun Place(room: PaddingValues, align: Alignment, content: @Composable () -> Unit) {
    val system = WindowInsets.systemBars.union(WindowInsets.displayCutout).union(WindowInsets.ime).asPaddingValues()
    val way = LocalLayoutDirection.current
    Box(
        Modifier.fillMaxSize().absolutePadding(
            max(system.calculateLeftPadding(way), room.calculateLeftPadding(way)) + 12.dp,
            max(system.calculateTopPadding(), room.calculateTopPadding()) + 8.dp,
            max(system.calculateRightPadding(way), room.calculateRightPadding(way)) + 12.dp,
            max(system.calculateBottomPadding(), room.calculateBottomPadding()) + 12.dp,
        ),
        align,
    ) { Column(Modifier.widthIn(max = 420.dp).fillMaxWidth(), Arrangement.spacedBy(8.dp)) { content() } }
}

/** A card that scrolls when it is taller than its place. One with a [title] takes a screen reader's focus. Its wait starts anew with [content], its place and the window's focus. */
@Composable
internal fun Surface(core: Core, title: String?, look: Look, fill: Color, content: Any?, inset: Dp = 20.dp, body: @Composable (Wait) -> Unit) {
    val wait = rememberWait(content)
    val prompts by core.part("prompts")
    val theme by core.part("theme")
    val still = theme.getBoolean("reduceMotion")
    val leaving = LocalLeaving.current
    val risen = presence(!leaving, still)
    val focus = LocalFocusManager.current
    LaunchedEffect(leaving) { if (leaving) focus.clearFocus() }
    Column(
        Modifier
            .fillMaxWidth()
            .then(if (leaving) Modifier.gone() else Modifier)
            .uncovered(wait)
            .modal()
            .then(if (title == null) Modifier else Modifier.semantics { paneTitle = title })
            .graphicsLayer {
                compositingStrategy = CompositingStrategy.ModulateAlpha
                alpha = part(risen.value, 0f, 0.7f)
                if (!still) translationY = (1f - risen.value) * RISES.toPx()
            }
            .card(look, fill)
            .verticalScroll(remember { ScrollState(0) })
            .padding(inset),
        Arrangement.spacedBy(16.dp),
    ) {
        // Above the buttons: a card grows upwards, so they stay under the finger.
        if (wait.covered) prompts.words("covered")?.let { Words(it, 15f, look.warning, Modifier.semantics { liveRegion = LiveRegionMode.Polite }) }
        body(wait)
    }
}

/** Starts anew with [content] and the window's focus. */
@Composable
internal fun rememberWait(content: Any?): Wait {
    val wait = remember { Wait() }
    val front = LocalWindowInfo.current.isWindowFocused
    DisposableEffect(content, front) {
        wait.restart()
        onDispose { }
    }
    return wait
}

internal class Wait {
    val guard = Guard(SystemClock::uptimeMillis)
    private var round by mutableIntStateOf(0)

    var covered by mutableStateOf(false)
        private set

    var through = false
        private set

    fun touched(event: MotionEvent) {
        through = Guard.covered(event.flags)
        guard.touched(event.flags)
        if (guard.overlaid) covered = true else if (event.actionMasked == MotionEvent.ACTION_UP) covered = false
    }

    fun restart() {
        guard.restart()
        round++
    }

    fun placed(at: Any) {
        if (guard.placed(at)) round++
    }

    @Composable
    fun ready(waits: Long): Boolean {
        val round = round
        val ready = remember(round, waits) { mutableStateOf(guard.left(waits) == 0L) }
        LaunchedEffect(round, waits) {
            while (guard.left(waits) > 0) delay(guard.left(waits))
            ready.value = true
        }
        return ready.value
    }
}

/** Ignores touches that pass through another app's window, and tells [wait] of windows beside the finger and of a new place. */
@OptIn(ExperimentalComposeUiApi::class)
internal fun Modifier.uncovered(wait: Wait) = onGloballyPositioned { wait.placed(it.boundsInWindow()) }.motionEventSpy(wait::touched).pointerInput(wait) {
    awaitPointerEventScope { while (true) awaitPointerEvent(PointerEventPass.Initial).let { event -> if (wait.through) event.changes.forEach { it.consume() } } }
}

internal fun Modifier.modal() = pointerInput(Unit) {
    awaitPointerEventScope { while (true) awaitPointerEvent(PointerEventPass.Final).changes.forEach { it.consume() } }
}

internal fun answer(core: Core, call: JSONObject, fields: Map<String, String> = emptyMap(), remember: Boolean? = null) {
    val full = JSONObject(call.toString())
    for ((name, value) in fields) full.put(name, value)
    if (remember != null) full.put("remember", remember)
    core.call(full)
}

internal fun Modifier.beside(close: () -> Unit) = pointerInput(close) { detectTapGestures { close() } }.semantics { onClick { close(); true } }

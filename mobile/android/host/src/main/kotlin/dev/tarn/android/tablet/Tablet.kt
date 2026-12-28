// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

package dev.tarn.android.tablet

import android.view.MotionEvent
import androidx.compose.animation.core.Animatable
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.WindowInsetsSides
import androidx.compose.foundation.layout.displayCutout
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.only
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.systemBars
import androidx.compose.foundation.layout.union
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.composed
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.graphics.toArgb
import androidx.compose.ui.input.pointer.PointerEventPass
import androidx.compose.ui.input.pointer.PointerEventType
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.LayoutCoordinates
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import androidx.compose.ui.zIndex
import dev.tarn.android.glass.glass
import dev.tarn.android.phone.Asked
import dev.tarn.android.phone.Changed
import dev.tarn.android.phone.Code
import dev.tarn.android.phone.Find
import dev.tarn.android.phone.Form
import dev.tarn.android.phone.Growers
import dev.tarn.android.phone.Json
import dev.tarn.android.phone.Lift
import dev.tarn.android.phone.LocalPictures
import dev.tarn.android.phone.Menu
import dev.tarn.android.phone.Opened
import dev.tarn.android.phone.Panel
import dev.tarn.android.phone.Pictures
import dev.tarn.android.phone.Player
import dev.tarn.android.phone.Presence
import dev.tarn.android.phone.Shown
import dev.tarn.android.phone.Site
import dev.tarn.android.phone.Tools
import dev.tarn.android.phone.below
import dev.tarn.android.phone.chrome
import dev.tarn.android.phone.command
import dev.tarn.android.phone.lasting
import dev.tarn.android.phone.menu
import dev.tarn.android.phone.opening
import dev.tarn.android.phone.presence
import dev.tarn.android.phone.signed
import dev.tarn.android.phone.signs
import dev.tarn.android.phone.tabMenu
import dev.tarn.android.phone.using
import dev.tarn.android.shell.Core
import dev.tarn.android.shell.FIND
import dev.tarn.android.shell.FRAME
import dev.tarn.android.shell.LINK
import dev.tarn.android.shell.MENU
import dev.tarn.android.shell.PAGE
import dev.tarn.android.shell.PageStage
import dev.tarn.android.shell.QR
import dev.tarn.android.shell.SETTINGS
import dev.tarn.android.shell.SHORTCUTS
import dev.tarn.android.shell.TRAIL
import org.json.JSONObject

/** What a tablet shows of [core] around the page: the glass sidebar beside it or a toolbar over it, the start page beneath them in [stage], and the command card and menus above. */
@Composable
internal fun Tablet(core: Core, stage: PageStage, state: TabletState, growers: Growers, screen: String, show: (String) -> Unit) {
    val phone = state.phone
    val look = phone.look
    val density = LocalDensity.current
    val way = LocalLayoutDirection.current
    val mirrored = way == LayoutDirection.Rtl
    val safe = WindowInsets.systemBars.union(WindowInsets.displayCutout)
    val lead = if (mirrored) safe.getRight(density, way) else safe.getLeft(density, way)
    val docked = state.layout.sidebar
    val beside = if (docked) lead + with(density) { (EDGE + side() + maxOf(EDGE, state.style.frame.page.dp)).roundToPx() } else 0
    val topped = !docked || state.layout.over
    var tall by remember(state.strip != null, state.style.slim) { mutableIntStateOf(with(density) { (if (state.strip != null) state.toolbar + STRIP else state.toolbar).roundToPx() }) }
    val above = if (topped) safe.getTop(density) + tall + with(density) { (EDGE * 2).roundToPx() } else 0

    val floats = phone.playing.takeIf { !docked }
    val sounds = presence(floats != null, look.still)
    var foot by remember { mutableIntStateOf(0) }

    val pictures = remember(core) { Pictures(core) }
    val carry = remember(core) { Carry(core) }
    val open = growers.open
    var from by remember { mutableStateOf(Rect.Zero) }
    val card = presence(phone.sheet != null, look.still)
    val opening = opening(open, look.still)
    val panel = presence(screen == MENU && phone.address != null, look.still)
    val finding = presence(screen == FIND, look.still)
    val code = presence(screen == QR, look.still)
    val keys = presence(screen == SHORTCUTS, look.still)
    val tools = using(phone, screen)
    val recent = presence(state.recent != null, look.still)
    val bar = remember { Presence(Animatable(if (topped) 1f else 0f)) }
    LaunchedEffect(topped, look.still) { bar.move(topped, look.still) }
    val drawn = docked || state.peeking
    val drawer = remember { Presence(Animatable(if (drawn) 1f else 0f)) }
    LaunchedEffect(drawn, look.still) { drawer.move(drawn, look.still) }

    fun run(call: JSONObject, from: Rect): Any? {
        val answer = core.call(call)
        (answer as? JSONObject)?.optJSONObject("confirm")?.let { open.asked = Asked(it, from, call) }
        return answer
    }
    fun held(site: Site, at: Rect) {
        tabMenu(core, site, at, 15.dp)?.let { open.held = it }
    }
    fun lineMenu(on: String, id: Long?, name: String, at: Rect) {
        val items = menu(core.call("sidebarMenu", "on" to on, "id" to id))
        fun edit(field: String, value: String) = core.call("group", "id" to id, "folder" to (on == "folder"), field to value).let { null }
        if (items.isNotEmpty()) open.held = Menu(name, at, 15.dp, items) { item ->
            val answer = run(command("sidebarCommand", "on" to on, "id" to id, "act" to item), at)
            val asks = answer as? JSONObject
            when {
                answer == "rename" -> Form("Rename", name, null, at) { text, _ -> edit("name", text) }
                asks?.has("source") == true -> Form(items.first { it.id == item }.label.removeSuffix("…"), "", null, at, asks.getString("source")) { source, _ ->
                    core.call("sidebarCommand", "on" to on, "id" to id, "act" to item, "source" to source) as? String
                }
                asks?.has("icons") == true -> {
                    val symbols = asks.getJSONArray("icons").run { List(length(), ::getString) }
                    val now = state.side.sign(on, id)
                    open.held = Menu(name, at, 15.dp, signs(symbols, now)) { sign -> signed(sign, symbols, now, at) { edit("icon", it) } }
                    null
                }
                else -> null
            }
        }
    }
    fun rowMenu(row: Found, at: Rect) {
        val items = menu(core.call("rowMenu", "id" to row.id))
        if (items.isNotEmpty()) open.held = Menu(row.site.title, at, 12.dp, items) { act -> run(command("rowCommand", "id" to row.id, "act" to act), at).let { null } }
    }
    val hands = Hands(
        address = { at ->
            from = at
            core.call("field", "new" to false)
        },
        menu = { at ->
            from = at
            growers.menu = at
            show(MENU)
        },
        trail = { at ->
            from = at
            show(TRAIL)
        },
        show = show,
        tab = { id, at -> state.tabs[id]?.site?.let { held(it, at) } },
        line = ::lineMenu,
        spaces = { at ->
            growers.menu = at
            open.held = Menu("Spaces", at, 15.dp, state.spaces.map { it.held }) { id ->
                state.spaces.flatMap { it.within + it }.firstOrNull { it.held.id == id }?.let { space -> if (space.call != null) run(space.call, at) else space.opens?.let(show) }
                null
            }
        },
        dots = { growers.menu = it },
    )

    val front = state.split?.front
    val blank = phone.document != null && state.split == null ||
        state.split?.panes?.any { (it.note != null || it.front && (phone.start != null || phone.document != null)) && if (mirrored) it.place[0] + it.place[2] > 0.999f else it.place[0] < 0.001f } == true
    val room = stage.room
    SideEffect {
        stage.framed(state.style.frame)
        stage.setBackgroundColor(if (look.seeThrough) 0 else (phone.ground?.takeIf { state.split == null && state.style.frame.page == 0f } ?: look.page).toArgb())
        carry.room = room
        stage.beneath = true
        stage.covered = if (floats == null) 0 else foot
        stage.cover(beside, above, look.bar.alpha < 1f && !blank, !look.still)
        stage.aside = card.visible || opening.form.visible
        stage.pageSize = phone.size?.let { IntSize(it.width, it.height) }
        stage.front = front?.place
    }
    Lift(stage, phone, if (floats == null) 0 else foot)
    val under = rememberUpdatedState<@Composable () -> Unit> {
        phone.start?.let { start -> InPane(front, stage) {
            StartPage(core, look, phone.scene, start, if (front == null) beside else 0, if (front == null) above else 0, ::held) { at ->
                open.form = Form("Add Quick Link", "", "", at) { name, url -> core.call("saveLink", "name" to name, "url" to url) as? String }
            }
        } }
        phone.document?.let { Json(core, stage, it, front, look, with(density) { stage.covered.toDp() }) }
    }
    DisposableEffect(stage) {
        val layer = chrome(stage.context)
        layer.setContent { CompositionLocalProvider(LocalPictures provides pictures) { under.value() } }
        stage.start.addView(layer)
        onDispose {
            stage.start.removeView(layer)
            stage.cover(0, 0, goesOn = false, glides = false)
            stage.aside = false
            stage.front = null
            stage.framed(FRAME)
        }
    }
    val inset = with(density) { (EDGE + side() + EDGE).toPx() } + lead
    fun edge(at: Offset, width: Float, height: Float, pressed: Boolean) {
        if (!state.style.autoHide || docked) return
        val x = if (mirrored) width - at.x else at.x
        if (state.peeking || x < inset) density.run { core.call("edge", "x" to x / this.density, "y" to at.y / this.density, "pressed" to pressed, "reach" to inset / this.density, "top" to 0, "bottom" to height / this.density) }
    }
    val told = rememberUpdatedState<(MotionEvent) -> Unit> { event ->
        val moves = event.actionMasked == MotionEvent.ACTION_HOVER_MOVE || event.actionMasked == MotionEvent.ACTION_HOVER_ENTER
        if (moves || event.actionMasked == MotionEvent.ACTION_DOWN) edge(Offset(event.x, event.y), stage.width.toFloat(), stage.height.toFloat(), !moves)
    }
    DisposableEffect(stage) {
        val watch: (MotionEvent) -> Unit = { told.value(it) }
        stage.watchers += watch
        onDispose { stage.watchers -= watch }
    }
    LaunchedEffect(screen) {
        if (screen == LINK) {
            show(PAGE)
            if (open.form == null) open.form = Form("Add Quick Link", "", "", from) { name, url -> core.call("saveLink", "link" to null, "name" to name, "url" to url) as? String }
        }
    }
    Changed(phone.start?.tiles?.map { listOf(it.title, it.link, it.tab) }, state.side, state.layout, phone.tab, mirrored) { open.held = null }

    CompositionLocalProvider(LocalPictures provides pictures, LocalStage provides stage) {
        val quiet = card.visible || panel.visible || code.visible || keys.visible || opening.visible || tools.visible
        Box(Modifier.fillMaxSize().then(if (quiet) Modifier.clearAndSetSemantics {} else Modifier)) {
            if (phone.start != null) InPane(front, stage) {
                StartField(core, stage, look, "Search or enter address", if (front == null) beside else 0, if (front == null) above else 0, { card.value.coerceIn(0f, 1f) }) { at ->
                    from = at
                    core.call("field", "new" to false)
                }
            }
            state.split?.let { Panes(stage, core, state, it, carry, hands, docked) }
            Landing(carry, look)
            if (drawer.visible) Sidebar(
                stage,
                core,
                state,
                carry,
                hands,
                Modifier
                    .zIndex(if (docked) 0f else 1f)
                    .offset { IntOffset(((drawer.value - 1) * (lead + (EDGE + side() + 24.dp).toPx())).toInt(), 0) }
                    .windowInsetsPadding(safe.only(WindowInsetsSides.Start + WindowInsetsSides.Vertical))
                    .padding(EDGE)
                    .width(with(density) { side() })
                    .fillMaxHeight()
                    .then(if (docked) Modifier else Modifier.pointed { edge(it, stage.width.toFloat(), stage.height.toFloat(), false) }),
            )
            if (bar.visible) Toolbar(stage, core, state, carry, hands, bar, { (drawer.value * beside).toInt() }) { tall = it }
            lasting(floats, sounds) { !it.private }?.let { playing ->
                Box(Modifier.align(Alignment.BottomCenter).onSizeChanged { foot = it.height }.windowInsetsPadding(safe.only(WindowInsetsSides.Horizontal + WindowInsetsSides.Bottom)).padding(EDGE).widthIn(max = 440.dp)) {
                    Player(stage, core, playing, look, sounds)
                }
            }
            Lifted(carry, state)
            Peek(stage, state, carry)
            if (recent.visible) {
                var shown by remember { mutableStateOf(state.recent) }
                state.recent?.let { shown = it }
                shown?.let { RecentTabs(stage, core, state, it, recent) }
            }
        }
        if (panel.visible) Shown(core, MENU) { shown ->
            Panel(core, stage, phone, shown, core.part("page").value, panel, from, { show(PAGE) }, show, true) { from = it }
        }
        Tools(core, stage, phone, tools, below(), from, show, near = true)
        if (keys.visible) Shortcuts(core, stage, look, keys, { show("$SETTINGS:shortcuts") }) { show(PAGE) }
        if (finding.visible) Shown(core, FIND) { Find(core, stage, phone, it, finding, from) { show(PAGE) } }
        if (code.visible) Shown(core, QR) { Code(stage, phone, it, code, from) { show(PAGE) } }
        if (card.visible) {
            var shown by remember { mutableStateOf(phone.sheet) }
            var found by remember { mutableStateOf(state.found) }
            phone.sheet?.let { shown = it; found = state.found }
            shown?.let { CommandCard(stage, state, it, found, core, card, from, beside, above, ::rowMenu) }
        }
        Opened(core, stage, phone, open, opening, near = true)
    }
}

/** The icon chosen for the folder or group [id]. */
private fun Side.sign(on: String, id: Long?): String =
    if (on == "folder") (pinned + groups.flatMap { it.lines } + loose).firstNotNullOfOrNull { (it as? Line.Folder)?.takeIf { folder -> folder.id == id }?.icon }.orEmpty()
    else (groups + listOfNotNull(top)).firstOrNull { it.id == id }?.icon.orEmpty()

/** Tells where on the root a pointer is that moves over this. */
private fun Modifier.pointed(at: (Offset) -> Unit) = composed {
    val place = remember { arrayOfNulls<LayoutCoordinates>(1) }
    val tell = rememberUpdatedState(at)
    onGloballyPositioned { place[0] = it }.pointerInput(Unit) {
        awaitPointerEventScope {
            while (true) {
                val event = awaitPointerEvent(PointerEventPass.Initial)
                if (event.type == PointerEventType.Move || event.type == PointerEventType.Enter) place[0]?.takeIf { it.isAttached }?.let { tell.value(it.localToRoot(event.changes.first().position)) }
            }
        }
    }
}

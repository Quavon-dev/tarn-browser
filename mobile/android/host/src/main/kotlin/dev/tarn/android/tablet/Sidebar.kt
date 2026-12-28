// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

package dev.tarn.android.tablet

import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.animateContentSize
import androidx.compose.animation.expandVertically
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.shrinkVertically
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.gestures.scrollBy
import androidx.compose.foundation.hoverable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyItemScope
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.drawWithCache
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ColorFilter
import androidx.compose.ui.graphics.ColorMatrix
import androidx.compose.ui.graphics.Paint
import androidx.compose.ui.graphics.luminance
import androidx.compose.ui.input.pointer.PointerEventPass
import androidx.compose.ui.input.pointer.PointerEventType
import androidx.compose.ui.input.pointer.isSecondaryPressed
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.boundsInRoot
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.semantics.CustomAccessibilityAction
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.customActions
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.isTraversalGroup
import androidx.compose.ui.semantics.onLongClick
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.semantics.traversalIndex
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import dev.tarn.android.cards.Glyph
import dev.tarn.android.cards.PrivateMark
import dev.tarn.android.glass.Glass
import dev.tarn.android.glass.glass
import dev.tarn.android.glass.rounded
import dev.tarn.android.phone.Agenda
import dev.tarn.android.phone.Controls
import dev.tarn.android.phone.Downloads
import dev.tarn.android.phone.Icon
import dev.tarn.android.phone.Icons
import dev.tarn.android.phone.Label
import dev.tarn.android.phone.Leads
import dev.tarn.android.phone.Look
import dev.tarn.android.phone.Named
import dev.tarn.android.phone.Site
import dev.tarn.android.phone.SiteIcon
import dev.tarn.android.phone.SiteName
import dev.tarn.android.phone.TOUCH
import dev.tarn.android.phone.acts
import dev.tarn.android.phone.command
import dev.tarn.android.phone.control
import dev.tarn.android.phone.edged
import dev.tarn.android.phone.holds
import dev.tarn.android.phone.lasting
import dev.tarn.android.phone.presence
import dev.tarn.android.phone.raised
import dev.tarn.android.phone.rememberTurn
import dev.tarn.android.phone.shownSpaces
import dev.tarn.android.phone.turned
import dev.tarn.android.phone.turns
import dev.tarn.android.phone.unfolding
import dev.tarn.android.shell.Core
import dev.tarn.android.shell.PageStage
import kotlinx.coroutines.delay
import org.json.JSONObject

private val SIDE = 272.dp

/** How wide the sidebar is: wider for large text, so the address and its warning stay whole. */
internal fun Density.side() = SIDE * fontScale.coerceIn(1f, 1.25f)
internal val EDGE = 7.dp
private val GAP = 7.dp
private const val ACTS_MS = 4000L
private val COMPACT_TILE = 36.dp

/** The height of a sidebar's row and of what is raised in it. */
internal val TabletState.step get() = if (style.compact) 40.dp else TOUCH
internal val TabletState.pill get() = if (style.compact) 36.dp else FIELD

/** How tall the address is, and how round what is raised in the sidebar. */
private val FIELD = 40.dp
internal val TAB = 14.dp

/** What the chrome's controls ask the screen for. */
internal class Hands(
    val address: (Rect) -> Unit,
    val menu: (Rect) -> Unit,
    val trail: (Rect) -> Unit,
    val show: (String) -> Unit,
    val tab: (String, Rect) -> Unit,
    val line: (String, Long?, String, Rect) -> Unit,
    val spaces: (Rect) -> Unit,
    val dots: (Rect) -> Unit,
)

@Composable
internal fun Sidebar(stage: PageStage, core: Core, state: TabletState, carry: Carry, hands: Hands, modifier: Modifier) {
    val look = state.phone.look
    val glass = remember(look.bar, look.light) { Glass.bar(look.bar, look.light) }
    val list = rememberLazyListState()
    // The list keeps its place by its rows, so what arrives above the first would stay out of sight.
    DisposableEffect(state.phone.day != null) {
        if (list.firstVisibleItemIndex == 0 && list.firstVisibleItemScrollOffset == 0) list.requestScrollToItem(0)
        onDispose { }
    }
    val spaces by core.part("spaces")
    val turn = rememberTurn(core, remember(spaces) { shownSpaces(spaces) }, look)
    val hover = remember { MutableInteractionSource() }
    val over = hovered(hover)
    var area by remember { mutableStateOf(Rect.Zero) }
    val reach = with(LocalDensity.current) { TOUCH.toPx() }
    val mirrored = LocalLayoutDirection.current == LayoutDirection.Rtl
    LaunchedEffect(carry.holds) {
        while (carry.holds) {
            withFrameNanos { }
            val by = when {
                carry.at.x !in area.left..area.right || !carry.lands -> 0f
                carry.at.y in area.top..area.top + reach -> -reach / 8
                carry.at.y in area.bottom - reach..area.bottom -> reach / 8
                else -> 0f
            }
            if (by != 0f && list.scrollBy(by) != 0f) carry.move(carry.at, mirrored)
        }
    }
    Column(modifier.glass(stage, glass, 22.dp).hoverable(hover).pointerInput(Unit) { }.padding(horizontal = 8.dp).semantics { isTraversalGroup = true }) {
        Row(Modifier.fillMaxWidth().padding(top = 4.dp), Arrangement.SpaceBetween) {
            SideTool(core, state)
            if (!state.layout.over) {
                Spacer(Modifier.size(TOUCH))
                Moves(core, state, hands)
            }
        }
        AnimatedVisibility(
            state.phone.address != null && !state.layout.over,
            enter = fadeIn(glide(look.still)) + expandVertically(glide(look.still)),
            exit = fadeOut(glide(look.still)) + shrinkVertically(glide(look.still)),
        ) { AddressPill(state, hands, Modifier.fillMaxWidth().padding(bottom = 5.dp)) }
        Box(Modifier.weight(1f).holds(turn).turns(turn, true)) {
            Leads(turn, look)
            Column(
                Modifier.fillMaxSize().turned(turn).carries(carry, hands.tab) { item, at -> hands.line("mark", item.mark, item.site.title, at) },
            ) {
                Tiles(core, state, carry, hands)
                LazyColumn(
                    Modifier.weight(1f).fillMaxWidth().onGloballyPositioned { area = it.boundsInRoot() }.spot(carry, "end", Drop(kind = "tab")),
                    list,
                ) { Lines(core, state, carry, hands, over) }
            }
        }
        val sounds = presence(state.phone.playing != null, look.still)
        lasting(state.phone.playing, sounds) { !it.private }?.let { playing ->
            Column(Modifier.fillMaxWidth().unfolding(sounds).padding(top = 6.dp).raised(state, 14.dp)) {
                Named(core, playing, look, Modifier.fillMaxWidth())
                Row(Modifier.fillMaxWidth(), Arrangement.SpaceEvenly) { Controls(core, playing, look) }
            }
        }
        Foot(core, state, hands)
    }
}

@Composable
internal fun SideTool(core: Core, state: TabletState) =
    Tool("sidebar", if (state.layout.sidebar) "Hide Sidebar" else "Show Sidebar", state.phone.look) { core.call("sidebar") }

/** Back and forward, which open the page history when held, and reload. */
@Composable
internal fun Moves(core: Core, state: TabletState, hands: Hands) {
    val at = remember { arrayOf(Rect.Zero, Rect.Zero) }
    fun placed(ix: Int) = Modifier.onGloballyPositioned { at[ix] = it.boundsInRoot() }
    val look = state.phone.look
    val shown = state.phone.address != null
    Tool("back", "Back", look, placed(0), state.back, trail = { hands.trail(at[0]) }) { core.call("pageBack") }
    Tool("forward", "Forward", look, placed(1), state.forward, trail = { hands.trail(at[1]) }) { core.call("forward") }
    if (state.phone.loading) Tool("close", "Stop", look) { core.call("stop") } else Tool("reload", "Reload", look, on = shown) { core.call("reload") }
}

/** What a screen reader comes to before what lies around it. */
internal fun Modifier.readsFirst() = semantics {
    isTraversalGroup = true
    traversalIndex = -1f
}

/** The address of the page, raised like the tab in front. Pressing it opens the command card, the shield of a page that is not secure its site card. */
@Composable
internal fun AddressPill(state: TabletState, hands: Hands, modifier: Modifier, middle: Boolean = false) {
    val look = state.phone.look
    val address = state.phone.address ?: return
    val ink = if (address.warning != null) look.notSecure else look.addressText
    var place by remember { mutableStateOf(Rect.Zero) }
    val fill = if (address.glass) Modifier.raised(state, FIELD / 2) else Modifier.raised(look, look.address, if (middle) FIELD / 2 else TAB)
    Box(modifier.readsFirst()) {
        Box(Modifier.matchParentSize().padding(vertical = (TOUCH - FIELD) / 2).onGloballyPositioned { place = it.boundsInRoot() }.then(fill))
        Row(Modifier.heightIn(min = TOUCH).padding(vertical = (TOUCH - FIELD) / 2), verticalAlignment = Alignment.CenterVertically) {
            Row(
                Modifier.weight(1f).heightIn(min = FIELD).control(look, FIELD / 2, address.spoken) { hands.address(place) }.padding(start = if (address.warning != null) 40.dp else 12.dp),
                Arrangement.spacedBy(9.dp),
                Alignment.CenterVertically,
            ) {
                if (address.secure) Icon(Icons.LOCK, 17.dp, ink)
                Box(Modifier.weight(1f).padding(start = if (!middle) 0.dp else if (address.warning != null) 8.dp else 58.dp).clearAndSetSemantics {}, if (middle) Alignment.Center else Alignment.CenterStart) {
                    // The end of a host names its owner, so a long one loses its start.
                    SiteName(state.host, 15f, ink)
                }
            }
            if (address.warning == null) Tool(state.shield.glyph, state.shield.label, look, ink = state.shield.ink, tall = FIELD) { hands.show("site") }
            Tool("ellipsis", "Page Menu", look, ink = look.addressText, tall = FIELD) { hands.menu(place) }
        }
        if (address.warning != null) Box(Modifier.size(TOUCH).control(look, TOUCH / 2, state.shield.label) { hands.show("site") }.padding(start = 10.5.dp), Alignment.CenterStart) { Icon(Icons.SHIELD_WARNING, 19.dp, ink) }
    }
}

@Composable
private fun Tiles(core: Core, state: TabletState, carry: Carry, hands: Hands) {
    val look = state.phone.look
    val side = state.side
    val opens = side.pins && carry.tab.let { it != null && it !in side.tiles }
    val usual = when (state.style.tiles) {
        "wide" -> 3
        "compact" -> 5
        else -> 4
    }
    val across = if (opens) usual + 1 else usual
    Column(Modifier.fillMaxWidth().animateContentSize(glide(look.still)), Arrangement.spacedBy(GAP)) {
        for (row in (side.tiles + listOfNotNull("".takeIf { opens })).chunked(across)) Row(Modifier.fillMaxWidth(), Arrangement.spacedBy(GAP)) {
            for (id in row) if (id.isEmpty()) Slot(state, carry, Modifier.weight(1f)) else Tile(core, state, id, carry, hands, Modifier.weight(1f))
        }
    }
}

/** The place a new tile would take. */
@Composable
private fun Slot(state: TabletState, carry: Carry, modifier: Modifier) {
    val look = state.phone.look
    val drop = Drop(kind = "tile")
    val over = carry.over?.spot?.drop == drop
    val shape = rounded(TAB)
    Box(modifier.height(state.tile).spot(carry, "slot", drop, GAP / 2).background(look.text.copy(alpha = if (over) 0.16f else 0.08f), shape).border(if (over) 2.dp else 1.dp, look.accent.copy(alpha = if (over) 1f else 0.5f), shape))
}

private val TabletState.tile get() = if (style.tiles == "compact") COMPACT_TILE else FIELD

@Composable
private fun Tile(core: Core, state: TabletState, id: String, carry: Carry, hands: Hands, modifier: Modifier) {
    val look = state.phone.look
    val tab = state.tabs[id] ?: return
    val shape = rounded(TAB)
    val front = id == state.phone.tab
    val glass = look.bar.alpha < 1f
    var place by remember { mutableStateOf(Rect.Zero) }
    Box(
        modifier
            .height(state.tile)
            .onGloballyPositioned { place = it.boundsInRoot() }
            .rests(core, id)
            .spot(carry, "tile $id", Drop(id, "tile"), GAP / 2)
            .landing(carry, look, id)
            .alpha(if (carry.tab == id) 0.35f else 1f)
            .then(if (front) Modifier.raised(state, TAB) else if (glass) Modifier.rimmed(state, TAB) else Modifier.background(look.field, shape))
            .tabbed(core, state, tab, front) { hands.tab(id, place) }
            .control(look, TAB, null) { core.call(tab.site.command) },
        Alignment.Center,
    ) {
        TabIcon(tab, state, if (state.style.tiles == "compact") 17.dp else 20.dp)
        if (tab.unread) Unread(look, Modifier.align(Alignment.TopEnd).padding(7.dp))
    }
}

/** A tab's icon, faint while it loads and, where the user wants that, grey while it sleeps. */
@Composable
internal fun TabIcon(tab: Tab, state: TabletState, size: Dp = 20.dp) {
    val dims = tab.asleep && state.style.dim
    val grey = if (dims) Modifier.drawWithCache {
        val paint = Paint().apply { colorFilter = GREY }
        onDrawWithContent {
            drawContext.canvas.saveLayer(Rect(Offset.Zero, this.size), paint)
            drawContent()
            drawContext.canvas.restore()
        }
    } else Modifier
    Box(Modifier.alpha(if (dims) 0.45f else if (tab.loading) 0.6f else 1f).then(grey)) { SiteIcon(tab.site, size, 5.dp, state.phone.look) }
}

private val GREY = ColorFilter.colorMatrix(ColorMatrix().apply { setToSaturation(0f) })

/** Tells the core of a pointer that rests on [tab], whose card it then shows. */
@Composable
internal fun Modifier.rests(core: Core, tab: String): Modifier {
    val source = remember { MutableInteractionSource() }
    val over = hovered(source)
    LaunchedEffect(over) { if (over) core.call("hover", "tab" to tab, "on" to true) }
    DisposableEffect(over) { onDispose { if (over) core.call("hover", "tab" to tab, "on" to false) } }
    return hoverable(source)
}

/** The mark of a tab with something new. */
@Composable
internal fun Unread(look: Look, modifier: Modifier) = Box(modifier.size(7.dp).background(look.accent, CircleShape))

@Composable
internal fun Modifier.tabbed(core: Core, state: TabletState, tab: Tab, front: Boolean, menu: (() -> Unit)?) = semantics {
    contentDescription = tab.spoken
    selected = front
    if (menu != null) onLongClick("Menu") { menu(); true }
}.acts(core, tab.site.tab!!, state.side)

@Suppress("FunctionName")
private fun LazyListScope.Lines(core: Core, state: TabletState, carry: Carry, hands: Hands, hover: Boolean) {
    val side = state.side
    val look = state.phone.look
    val pin = side.pinned.firstNotNullOfOrNull { (it as? Line.Tabs)?.ids?.first() }
    val loose = side.loose.firstNotNullOfOrNull { (it as? Line.Tabs)?.ids?.first() }
    val end = side.loose.lastOrNull()?.let { (it as? Line.Tabs)?.ids?.last() }
    fun lines(lines: List<Line>, kind: String, group: Long? = null) = lines.forEach { line ->
        when (line) {
            is Line.Tabs -> item("tabs ${line.ids.joinToString()}") { Tabs(core, state, line, kind, carry, hands, end, moves(look)) }
            is Line.Folder -> item("folder ${line.id}") {
                Head(state, carry, line.name, line.spoken, line.icon, if (line.open) "folder-open" else "folder", null, line.open, line.holds, line.depth, Drop(kind = "pinned", folder = line.id), moves(look), { hands.line("folder", line.id, line.name, it) }) {
                    core.call("group", "id" to line.id, "folder" to true, "collapsed" to line.open)
                }
            }
        }
    }
    fun group(group: Group) {
        item("group ${group.id}") {
            Head(state, carry, group.name, group.spoken, group.icon, "group", group.tint, group.open, group.holds, 0, Drop(kind = "tab", group = group.id), moves(look), { hands.line("group", group.id, group.name, it) }) {
                core.call("group", "id" to group.id, "collapsed" to group.open)
            }
        }
        lines(group.lines, "tab", group.id)
    }
    state.phone.day?.let { day -> item("calendar") { Agenda(core, day, look, moves(look).padding(top = 4.dp)) } }
    item("title") { Title(state, carry, hands, if (pin != null) Drop(pin, "pinned", first = true) else Drop(kind = "pinned"), moves(look)) }
    lines(side.pinned, "pinned")
    side.top?.let(::group)
    Lists(core, state, carry, hands) { moves(look) }
    item("line") { Divider(core, state, carry, hover, hands, moves(look)) }
    item("new") {
        Box(moves(look).fillMaxWidth().height(state.step).spot(carry, "new", if (loose != null) Drop(loose, "tab", first = true) else Drop(kind = "tab")), Alignment.Center) {
            Row(
                Modifier.fillMaxWidth().height(state.pill).then(if (side.fresh) Modifier.raised(state, TAB) else Modifier).semantics { selected = side.fresh }
                    .control(look, TAB, null) { core.call("newTab") }.padding(horizontal = 9.dp),
                Arrangement.spacedBy(12.dp),
                Alignment.CenterVertically,
            ) {
                Glyph("plus", 20.dp, look.text)
                Name("New Tab", 15f, look.text, strong = side.fresh)
            }
        }
    }
    side.groups.forEach(::group)
    lines(side.loose, "tab")
}

private fun LazyItemScope.moves(look: Look) = Modifier.animateItem(glide(look.still), glide(look.still), glide(look.still))

@Composable
private fun Title(state: TabletState, carry: Carry, hands: Hands, drop: Drop, modifier: Modifier) {
    val look = state.phone.look
    var place by remember { mutableStateOf(Rect.Zero) }
    Row(
        modifier.fillMaxWidth().heightIn(min = 40.dp).spot(carry, "title", drop).onGloballyPositioned { place = it.boundsInRoot() }
            .menus { hands.line("space", null, state.side.title.orEmpty(), place) }.padding(horizontal = 9.dp).padding(bottom = 5.dp),
        Arrangement.SpaceBetween,
        Alignment.Bottom,
    ) { Name(state.side.title.orEmpty(), 14f, look.muted, Modifier.weight(1f, false).semantics { heading() }, true) }
}

/** Opens a menu for a long press or a mouse's other button. */
@Composable
internal fun Modifier.menus(open: () -> Unit) =
    other(open).combinedClickable(remember { MutableInteractionSource() }, null, onLongClickLabel = "Menu", onLongClick = open) { }

/** Answers a mouse's other button. */
internal fun Modifier.other(press: () -> Unit) = pointerInput(press) {
    awaitPointerEventScope {
        while (true) {
            val event = awaitPointerEvent(PointerEventPass.Initial)
            if (event.type == PointerEventType.Press && event.buttons.isSecondaryPressed) {
                event.changes.forEach { it.consume() }
                press()
            }
        }
    }
}

@Composable
private fun Divider(core: Core, state: TabletState, carry: Carry, hover: Boolean, hands: Hands, modifier: Modifier) {
    val look = state.phone.look
    var asked by remember { mutableStateOf(false) }
    val shown = (hover || asked) && state.side.acts.isNotEmpty() && carry.tab == null
    LaunchedEffect(asked) {
        if (!asked) return@LaunchedEffect
        delay(ACTS_MS)
        asked = false
    }
    Row(
        modifier
            .fillMaxWidth()
            .heightIn(min = 30.dp)
            .spot(carry, "line", Drop(kind = "pinned"))
            .menus { asked = true }
            .semantics { customActions = state.side.acts.map { act -> CustomAccessibilityAction(act.label) { core.call(act.call); true } } }
            .padding(horizontal = 9.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Box(Modifier.weight(1f).height(1.dp).background(look.text.copy(alpha = 0.16f)))
        for (act in state.side.acts) AnimatedVisibility(shown, enter = fadeIn(glide(look.still)), exit = fadeOut(glide(look.still))) {
            Box(Modifier.heightIn(min = 30.dp).control(look, 14.dp, null) {
                asked = false
                core.call(act.call)
            }.padding(horizontal = 10.dp), Alignment.Center) { Label(act.label, 14f, look.muted, weight = FontWeight.Medium) }
        }
    }
}

/** The line of a folder or a group. Pressing it opens or closes it. */
@Composable
private fun Head(state: TabletState, carry: Carry, name: String, spoken: String, icon: String, otherwise: String, tint: Color?, open: Boolean, holds: Holds?, depth: Int, drop: Drop, modifier: Modifier, menu: (Rect) -> Unit, press: () -> Unit) {
    val look = state.phone.look
    val cards = state.style.cards
    var place by remember { mutableStateOf(Rect.Zero) }
    val over = carry.over?.spot?.drop == drop
    Box(modifier.fillMaxWidth().height(state.step).spot(carry, drop, drop).onGloballyPositioned { place = it.boundsInRoot() }, Alignment.Center) {
        Row(
            Modifier
                .fillMaxWidth()
                .height(state.pill)
                .then(if (over) Modifier.taking(state) else Modifier)
                .semantics {
                    contentDescription = spoken
                    if (drop.folder != null) stateDescription = if (open) "Open" else "Closed"
                }
                .other { menu(place) }
                .control(look, TAB, null, { menu(place) }, "Menu", press)
                .padding(start = 9.dp + 14.dp * depth, end = 9.dp),
            Arrangement.spacedBy(12.dp),
            Alignment.CenterVertically,
        ) {
            if (cards || tint == null) Box(Modifier.size(20.dp), Alignment.Center) { Sign(icon, otherwise, 19.dp, tint ?: look.muted) }
            else Box(Modifier.size(22.dp).background(tint, rounded(7.dp)), Alignment.Center) { Sign(icon, otherwise, 14.dp, if (tint.luminance() > 0.4f) Color.Black else Color.White) }
            Name(name, 15f, look.text, Modifier.weight(1f), true)
            if (cards && holds != null && holds.count > 0) Row(Modifier.clearAndSetSemantics {}, Arrangement.spacedBy(4.dp), Alignment.CenterVertically) {
                for (site in holds.sites) SiteIcon(Site("", "", site, null, JSONObject()), 15.dp, 4.dp, look)
                Label("${holds.count}", 13f, look.muted, Modifier.padding(start = 3.dp))
            }
        }
    }
}

@Composable
private fun Tabs(core: Core, state: TabletState, line: Line.Tabs, kind: String, carry: Carry, hands: Hands, end: String?, modifier: Modifier) {
    val look = state.phone.look
    val front = state.phone.tab in line.ids
    Box(modifier.fillMaxWidth().height(state.step), Alignment.Center) {
        Row(Modifier.fillMaxWidth().height(state.pill).then(if (front) Modifier.raised(state, TAB) else Modifier)) {
            line.ids.forEachIndexed { at, id ->
                if (at > 0) Seam(look)
                TabCell(core, state, id, line.depth.takeIf { at == 0 } ?: 0, line.ids.size > 1, kind, carry, hands, id == end, Modifier.weight(1f))
            }
        }
    }
}

/** The line between the tabs of a split. */
@Composable
internal fun Seam(look: Look) = Box(Modifier.padding(vertical = 10.dp).fillMaxHeight().width(1.dp).background(look.text.copy(alpha = 0.16f)))

/** A tab with its name. [across]: tabs lie side by side there. */
@Composable
internal fun TabCell(core: Core, state: TabletState, id: String, depth: Int, small: Boolean, kind: String, carry: Carry, hands: Hands, last: Boolean, modifier: Modifier, across: Boolean = false) {
    val look = state.phone.look
    val tab = state.tabs[id] ?: return
    val front = id == state.phone.tab
    val hover = remember { MutableInteractionSource() }
    val over = hovered(hover)
    var place by remember { mutableStateOf(Rect.Zero) }
    Row(
        modifier
            .fillMaxHeight()
            .spot(carry, "tab $id", Drop(id, kind, across = across), if (across) 0.dp else (state.step - state.pill) / 2)
            .onGloballyPositioned { place = it.boundsInRoot() }
            .landing(carry, look, id, last)
            .hoverable(hover)
            .rests(core, id)
            .background(if (over && !front) look.text.copy(alpha = 0.06f) else Color.Transparent, rounded(TAB))
            .alpha(if (carry.tab == id) 0.35f else 1f)
            .tabbed(core, state, tab, front) { hands.tab(id, place) }
            .control(look, TAB, null) { core.call(tab.site.command) }
            .padding(start = 9.dp + 14.dp * depth, end = if (over && !small) 2.dp else 9.dp),
        Arrangement.spacedBy(12.dp),
        Alignment.CenterVertically,
    ) {
        TabIcon(tab, state)
        Name(tab.site.title, 15f, look.text, Modifier.weight(1f), front)
        if (tab.asleep && state.style.dim) Glyph("moon", 14.dp, look.muted)
        if (tab.muted || tab.playing) Glyph(if (tab.muted) "volume-x" else "volume-2", 16.dp, look.muted)
        if (tab.unread) Unread(look, Modifier)
        if (over && !small && carry.tab == null) Box(Modifier.size(36.dp).control(look, 10.dp, "Close Tab") { core.call("close", "tab" to id) }, Alignment.Center) { Glyph("close", 15.dp, look.muted) }
    }
}

@Composable
private fun Foot(core: Core, state: TabletState, hands: Hands) {
    val look = state.phone.look
    Row(Modifier.fillMaxWidth().padding(bottom = 4.dp), Arrangement.SpaceBetween, Alignment.CenterVertically) {
        Saves(state, look.muted, hands)
        SpaceDots(core, state, hands, Modifier.weight(1f))
        Tool("person", "Profile and Settings", look, ink = look.muted) { hands.show("settings") }
    }
}

@Composable
internal fun Saves(state: TabletState, ink: Color, hands: Hands) {
    val look = state.phone.look
    Tool("circle-arrow-down", state.side.ring?.label ?: "Downloads", look, mark = { Downloads(state.side.ring, look, 36.dp, 20.dp, ink) }) { hands.show("downloads") }
}

/** The spaces as dots, the one shown in blue. Pressing them lists the spaces. */
@Composable
internal fun SpaceDots(core: Core, state: TabletState, hands: Hands, modifier: Modifier) {
    val look = state.phone.look
    val dots = state.side.dots
    var place by remember { mutableStateOf(Rect.Zero) }
    Box(
        modifier.heightIn(min = TOUCH).onGloballyPositioned { place = it.boundsInRoot(); hands.dots(place) }.control(look, 24.dp, "Spaces, ${state.side.title.orEmpty()}") { hands.spaces(place) },
        Alignment.Center,
    ) {
        if (state.phone.mode != null) PrivateMark(core)
        else Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
            for (at in 0 until maxOf(1, dots.size)) Box(Modifier.size(7.dp).background(if (dots.size < 2 || at == state.side.dot) look.accent else look.text.copy(alpha = 0.24f), CircleShape))
        }
    }
}

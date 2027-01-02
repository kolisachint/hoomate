package dev.hoomate.app

import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.slideInHorizontally
import androidx.compose.animation.slideOutHorizontally
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.ScrollState
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.interaction.DragInteraction
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.WindowInsetsSides
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.defaultMinSize
import androidx.compose.foundation.layout.displayCutout
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.ime
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.only
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBars
import androidx.compose.foundation.layout.union
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.layout.windowInsetsTopHeight
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveableStateHolder
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import dev.hoomate.core.ConnState
import dev.hoomate.core.MenuNode
import dev.hoomate.core.PlaceId
import dev.hoomate.core.documentIsHtml
import dev.hoomate.core.documentName
import dev.hoomate.core.offlineLine
import dev.hoomate.core.phoneSettingsPages
import kotlinx.coroutines.launch

// What is around every page: the notices at the top, and at the bottom the page's box and the bar.

@Composable
fun App(store: Store, nav: Nav) {
    CompositionLocalProvider(LocalStore provides store, LocalNav provides nav) {
        Box(Modifier.fillMaxSize().background(ink.bg)) {
            if (store.paired) {
                Pages()
                Sheets()
            } else {
                PairingView()
            }
            NoticePills(Modifier.align(Alignment.TopCenter))
        }
    }
    // The channel that was just made has reached the phone.
    LaunchedEffect(store.made) {
        val id = store.made ?: return@LaunchedEffect
        store.made = null
        nav.open(Page.Channel(id))
    }
}

/** What is open: a place, or a page over it. */
private data class Spot(val place: PlaceId, val page: Page?, val depth: Int) {
    /** Names its scroll and what is folded on it, while it is open. */
    val key = if (page == null) place.name else "$depth $page"
}

@Composable
private fun Pages() {
    val nav = LocalNav.current
    val typing = WindowInsets.ime.getBottom(LocalDensity.current) > 0
    SideEffect { nav.typing = typing }
    val spot = Spot(nav.place, nav.page, nav.path.size)
    val kept = rememberSaveableStateHolder()
    val seen = remember { mutableSetOf<Spot>() }
    SideEffect {
        // A page that was left starts at its top the next time; a place stays where it was.
        seen.add(spot)
        val gone = seen.filter { it.page != null && nav.path.getOrNull(it.depth - 1) != it.page }
        gone.forEach { kept.removeState(it.key) }
        seen.removeAll(gone.toSet())
    }
    AnimatedContent(
        spot, Modifier.fillMaxSize(), label = "page", contentKey = { it.key },
        transitionSpec = {
            val way = targetState.depth.compareTo(initialState.depth)
            if (way == 0) fadeIn(tween(120)) togetherWith fadeOut(tween(90))
            else (slideInHorizontally(tween(220)) { way * it / 6 } + fadeIn(tween(160))) togetherWith
                (slideOutHorizontally(tween(220)) { -way * it / 10 } + fadeOut(tween(120)))
        },
    ) { at ->
        kept.SaveableStateProvider(at.key) { PageView(at.place, at.page) }
    }
}

@Composable
private fun PageView(place: PlaceId, page: Page?) {
    when (page) {
        null -> when (place) {
            PlaceId.HOME, PlaceId.SCHEDULED -> HomeView()
            PlaceId.CHAT -> ChatView()
            PlaceId.CHANNELS -> ChannelsView()
            PlaceId.ARTEFACTS -> ArtefactsView(null)
        }
        Page.Scheduled -> ScheduledView()
        is Page.Channel -> ChannelView(page.id)
        is Page.Task -> TaskView(page.id)
        is Page.Artefact -> ArtefactView(page.id)
        is Page.File -> FileView(page.channel, page.path)
        is Page.Files -> ArtefactsView(page.channel)
        is Page.Context -> ContextView(page.channel)
        Page.Settings -> SettingsView()
        is Page.Section -> SettingsSectionView(page.id)
        is Page.ChannelSettings -> ChannelSettingsView(page.channel)
        is Page.Instructions -> InstructionsView(page.channel)
    }
}

/** The sides of the screen that a notch or the buttons of a turned phone take. */
@Composable
fun Modifier.sides(): Modifier =
    windowInsetsPadding(WindowInsets.displayCutout.union(WindowInsets.navigationBars).only(WindowInsetsSides.Horizontal))

/**
 * A page between the clock and the bar, with its box over the bar. `content` gets the room that
 * both take, and its words scroll under them.
 */
@Composable
fun Framed(page: Page?, box: (@Composable () -> Unit)? = null, content: @Composable (PaddingValues) -> Unit) {
    val store = LocalStore.current
    val nav = LocalNav.current
    val density = LocalDensity.current
    if (page != null) {
        DisposableEffect(page) {
            store.opened(page)
            onDispose { store.left(page) }
        }
    }
    val away = nav.barAway && page != null
    var high by remember { mutableStateOf(if (page == null) 150.dp else 90.dp) }
    val moved by animateFloatAsState(if (away) 1f else 0f, tween(200), label = "bar")
    Box(Modifier.fillMaxSize().background(ink.bg)) {
        Box(
            Modifier.fillMaxSize().sides().pointerInput(nav) {
                // A tap beside everything that can be pressed brings the bar back.
                detectTapGestures { nav.showBar() }
            },
        ) { content(PaddingValues(top = WindowInsets.statusBars.asPaddingValues().calculateTopPadding(), bottom = high)) }
        // Words that scroll away don't run behind the clock.
        Spacer(Modifier.fillMaxWidth().windowInsetsTopHeight(WindowInsets.statusBars).background(ink.bg))
        Column(
            Modifier.align(Alignment.BottomCenter).fillMaxWidth()
                .onSizeChanged {
                    high = with(density) { it.height.toDp() }
                    nav.barRoom = high.value
                }
                // The box stays alive while it makes room: it may hold words or files.
                .graphicsLayer {
                    translationY = moved * size.height
                    alpha = 1f - moved
                }
                .then(if (away) Modifier.clearAndSetSemantics { } else Modifier)
                .background(Brush.verticalGradient(0f to ink.bg.copy(alpha = 0f), 0.3f to ink.bg.copy(alpha = 0.94f), 1f to ink.bg))
                .windowInsetsPadding(WindowInsets.navigationBars.union(WindowInsets.ime)).sides()
                .padding(start = 12.dp, end = 12.dp, top = 10.dp, bottom = 6.dp),
            Arrangement.spacedBy(8.dp), Alignment.CenterHorizontally,
        ) {
            if (!nav.focus || page == null) box?.invoke()
            if (!nav.typing) BottomBar(page)
        }
    }
}

/** The page's words, scrolling. A second tap on the place in the bar goes to its top. */
@Composable
fun PageScroll(page: Page?, box: (@Composable () -> Unit)? = null, spacing: Dp = 8.dp, content: @Composable ColumnScope.() -> Unit) {
    val nav = LocalNav.current
    Framed(page, box) { room ->
        val scroll = rememberScrollState()
        Reads(scroll)
        LaunchedEffect(nav.toTop) { if (nav.toTop > 0 && page == null) scroll.animateScrollTo(0) }
        Box(Modifier.fillMaxSize().verticalScroll(scroll), Alignment.TopCenter) {
            Column(
                // On a wide screen lines stay short enough to read.
                Modifier.widthIn(max = 720.dp).fillMaxWidth().padding(room).padding(horizontal = 16.dp),
                Arrangement.spacedBy(spacing), content = content,
            )
        }
    }
}

/** Tells the bar where the words are, so that it makes room as they are read. */
@Composable
fun Reads(scroll: ScrollState) {
    val nav = LocalNav.current
    val density = LocalDensity.current
    LaunchedEffect(scroll) {
        // Only a finger puts the bar away: a fling after it counts, a jump of the app's does not.
        var finger = false
        launch { scroll.interactionSource.interactions.collect { if (it is DragInteraction.Start) finger = true } }
        launch { snapshotFlow { scroll.isScrollInProgress }.collect { if (!it) finger = false } }
        snapshotFlow { scroll.value to scroll.maxValue }.collect { (at, length) ->
            if (length == Int.MAX_VALUE) return@collect
            with(density) { nav.scrolled(at.toDp().value, length.toDp().value, feed = false, finger = finger) }
        }
    }
}

/** Under a page's name while the laptop can't be reached. */
@Composable
fun OfflineLine() {
    val store = LocalStore.current
    val words = when {
        !store.offline -> store.read { it.laptopTrouble() } ?: return
        store.conn == ConnState.Connecting -> "Connecting to your laptop…"
        else -> offlineLine()
    }
    Words(
        words, Type.note, ink.muted,
        modifier = Modifier.fillMaxWidth().clip(RoundedCornerShape(12.dp)).background(ink.panel)
            .padding(horizontal = 12.dp, vertical = 8.dp).tag("offline"),
    )
}

/** What was just done, with Undo, for a moment. */
@Composable
fun NoticePills(modifier: Modifier = Modifier) {
    val store = LocalStore.current
    Column(
        modifier.windowInsetsPadding(WindowInsets.statusBars).sides().padding(horizontal = 20.dp, vertical = 6.dp),
        Arrangement.spacedBy(6.dp), Alignment.CenterHorizontally,
    ) {
        for (notice in store.notices) {
            val shape = RoundedCornerShape(18.dp)
            Row(
                Modifier.floating(shape).background(ink.text).tag("notice"),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Words(
                    notice.text, Type.sub, ink.bg,
                    modifier = Modifier.weight(1f, fill = false).padding(start = 16.dp, end = if (notice.undo == null) 16.dp else 4.dp, top = 11.dp, bottom = 11.dp),
                )
                if (notice.undo != null) {
                    Box(
                        Modifier.defaultMinSize(64.dp, 44.dp).clickable(role = Role.Button) { store.undo(notice) }.tag("notice.undo"),
                        Alignment.Center,
                    ) { Words("Undo", Type.sub, ink.bg, FontWeight.Bold) }
                }
            }
        }
    }
}

// ---- the bar ----

/** What the bar says about an open page, and the place a tap on it goes to the top of. */
private class Location(val place: PlaceId, val name: String, val line: String)

private fun locate(page: Page, store: Store): Location {
    fun inChannel(id: String, line: String?): Location {
        val channel = store.channel(id)
        val chat = channel?.chat ?: false
        return Location(
            if (chat) PlaceId.CHAT else PlaceId.CHANNELS, channel?.name ?: "Channel",
            line ?: if (chat) "Chat" else channel?.group.orEmpty().ifEmpty { "Channel" },
        )
    }
    return when (page) {
        is Page.Artefact -> {
            val info = store.artefact(page.id)
            val line = info?.let { if (it.version > 1u) "${it.row.tag}, version ${it.version}" else it.row.tag }
            Location(PlaceId.ARTEFACTS, info?.row?.name ?: "Artefact", line ?: "Removed")
        }
        is Page.File -> Location(PlaceId.ARTEFACTS, documentName(page.path), "File")
        is Page.Task -> {
            val task = store.task(page.id)
            Location(PlaceId.CHANNELS, task?.title ?: "Task", task?.let { store.channel(it.channelId)?.name }.orEmpty())
        }
        is Page.Channel -> inChannel(page.id, null)
        is Page.Files -> inChannel(page.channel, "Artefacts")
        is Page.Context -> inChannel(page.channel, "Context")
        is Page.ChannelSettings -> inChannel(page.channel, "Settings")
        is Page.Instructions -> inChannel(page.channel, "Instructions")
        Page.Scheduled -> Location(PlaceId.HOME, PlaceId.SCHEDULED.word, PlaceId.HOME.word)
        Page.Settings -> Location(PlaceId.HOME, "Settings", PlaceId.HOME.word)
        is Page.Section -> Location(PlaceId.HOME, sectionNamed(page.id)?.name ?: "Settings", "Settings")
    }
}

private val sections by lazy { phoneSettingsPages() }

fun sectionNamed(id: String) = sections.firstOrNull { it.id == id }

/** Words in the bar stop growing where they would no longer fit. */
@Composable
private fun Capped(content: @Composable () -> Unit) {
    val d = LocalDensity.current
    CompositionLocalProvider(LocalDensity provides Density(d.density, d.fontScale.coerceAtMost(1.25f)), content = content)
}

/**
 * The bar that floats at the bottom: the four places, or Back and what is open. Now is always
 * last, in its own circle.
 */
@Composable
fun BottomBar(page: Page?) {
    val nav = LocalNav.current
    if (nav.focus && page != null) {
        // Focus: the bar is away, and this brings it back.
        Box(
            Modifier.fillMaxWidth().height(30.dp).clickable(onClickLabel = "Leave focus") { nav.focus = false }.tag("focus.leave"),
            Alignment.Center,
        ) { Box(Modifier.size(40.dp, 5.dp).clip(CircleShape).background(ink.faint)) }
        return
    }
    Capped {
        Column(Modifier.widthIn(max = 720.dp), Arrangement.spacedBy(10.dp)) {
            if (page == null && nav.place != PlaceId.CHAT) AskPill()
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                Row(
                    Modifier.weight(1f).height(62.dp).floating(RoundedCornerShape(31.dp)).padding(horizontal = 6.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) { if (page == null) for (place in Nav.places) Tab(place) else OnPage(page) }
                NowButton()
            }
        }
    }
}

@Composable
private fun RowScope.Tab(place: PlaceId) {
    val store = LocalStore.current
    val nav = LocalNav.current
    val on = nav.place == place
    val color = if (on) ink.accent else ink.muted
    val waits = if (place == PlaceId.HOME) store.read { it.waits() }?.toInt() ?: 0 else 0
    val fresh = place == PlaceId.ARTEFACTS && store.read { it.hasNewArtefacts() } == true
    Column(
        Modifier.weight(1f).height(54.dp).clip(RoundedCornerShape(27.dp))
            .background(if (on) ink.selection.copy(alpha = 0.6f) else androidx.compose.ui.graphics.Color.Transparent)
            .clickable(role = Role.Tab) { nav.go(place) }
            .semantics { selected = on }.tag("place.${place.word}"),
        Arrangement.spacedBy(2.dp, Alignment.CenterVertically), Alignment.CenterHorizontally,
    ) {
        Box {
            Glyph(place.icon, color, 23.dp)
            if (waits > 0) {
                Box(
                    Modifier.align(Alignment.TopEnd).offset(13.dp, (-5).dp).defaultMinSize(17.dp, 17.dp).clip(CircleShape)
                        .background(ink.amberSoft).padding(horizontal = 4.dp)
                        .semantics { contentDescription = if (waits == 1) "1 needs you" else "$waits need you" },
                    Alignment.Center,
                ) { Words("$waits", Type.small, ink.amber, FontWeight.Bold) }
            }
            if (fresh) {
                Box(
                    Modifier.align(Alignment.TopEnd).offset(4.dp, (-1).dp).size(7.dp).clip(CircleShape).background(ink.accent)
                        .semantics { contentDescription = "New" },
                )
            }
        }
        Words(place.word, Type.small, color, if (on) FontWeight.SemiBold else FontWeight.Medium, lines = 1)
    }
}

@Composable
private fun RowScope.OnPage(page: Page) {
    val store = LocalStore.current
    val nav = LocalNav.current
    val at = locate(page, store)
    RoundButton(Glyphs.back, "Back", "bar.back") { nav.back() }
    Row(
        Modifier.weight(1f).height(50.dp).clip(RoundedCornerShape(14.dp))
            .clickable(onClickLabel = "Go to ${at.place.word}", role = Role.Button) { nav.go(at.place) }
            .padding(horizontal = 4.dp).tag("bar.place"),
        Arrangement.spacedBy(9.dp), Alignment.CenterVertically,
    ) {
        Glyph(at.place.icon, ink.accent, 20.dp)
        Column {
            Words(at.name, Type.sub, weight = FontWeight.Bold, lines = 1)
            if (at.line.isNotEmpty()) Words(at.line, Type.small, ink.muted, lines = 1)
        }
    }
    when (page) {
        is Page.Channel -> store.channel(page.id)?.let { channel ->
            if (channel.artefacts > 0u) {
                Row(
                    Modifier.height(48.dp).clip(CircleShape).clickable(role = Role.Button) { nav.open(Page.Files(page.id)) }
                        .padding(horizontal = 8.dp).semantics { contentDescription = "Artefacts here, ${channel.artefacts}" }
                        .tag("bar.artefacts"),
                    Arrangement.spacedBy(3.dp), Alignment.CenterVertically,
                ) {
                    Glyph(Glyphs.artefacts, ink.muted, 19.dp)
                    Words("${channel.artefacts}", Type.note, ink.muted, FontWeight.SemiBold)
                }
            }
            Options(MenuNode.Channel(page.id))
        }
        is Page.Task -> if (store.task(page.id) != null) Options(MenuNode.Task(page.id))
        is Page.Artefact -> if (store.artefact(page.id) != null) {
            val asks = nav.asking == page.id
            RoundButton(Glyphs.chat, "Ask about this", "bar.ask", if (asks) ink.accent else ink.text, 42.dp) {
                nav.ask(if (asks) null else page.id)
            }
            RoundButton(Glyphs.share, "Share", "bar.share", ink.text, 42.dp) { store.take(page.id, share = true) }
            Options(MenuNode.Artefact(page.id))
        }
        else -> {}
    }
}

@Composable
private fun Options(node: MenuNode) {
    val store = LocalStore.current
    val nav = LocalNav.current
    var open by remember { mutableStateOf(false) }
    Box {
        RoundButton(Glyphs.more, "Options", "bar.options", ink.muted, 42.dp) { open = true }
        NodeMenu(node, open, { close ->
            val doc = store.document
            if (node is MenuNode.Artefact && doc != null && doc.isFile(store.artefact(node.v1)) && documentIsHtml(doc.path)) {
                MenuRow("Reload", Glyphs.again) {
                    close()
                    nav.web?.reload()
                }
            }
            MenuRow("Focus", Glyphs.focus) {
                close()
                nav.focus = true
            }
        }) { open = false }
    }
}

/** How the agents stand, in a circle: a ring with how many work. */
@Composable
private fun NowButton() {
    val store = LocalStore.current
    val nav = LocalNav.current
    val now = store.live { it.nowPage() }
    val running = now?.running?.toInt() ?: 0
    Box(
        Modifier.size(62.dp).floating(CircleShape).clickable(role = Role.Button) { nav.sheet = Sheet.Now }
            .semantics { contentDescription = "Now: ${now?.spoken.orEmpty()}" }.tag("bar.now"),
        Alignment.Center,
    ) {
        if (running > 0) ProgressRing(now?.part ?: 0f, if (now?.moving == true) ink.accent else ink.muted, 36.dp, 3.dp)
        else Box(Modifier.size(36.dp).then(Modifier.background(ink.border, CircleShape)).padding(3.dp).background(ink.card, CircleShape))
        // Nothing works: no "0" that asks what it counts.
        if (running > 0) Words("$running", Type.sub, ink.text, FontWeight.Bold) else Glyph(Glyphs.bolt, ink.faint, 17.dp)
    }
}

/** Opens the one box that asks, finds and schedules. */
@Composable
fun AskPill() {
    val nav = LocalNav.current
    Row(
        Modifier.fillMaxWidth().heightIn(min = 50.dp).floating(RoundedCornerShape(25.dp)).clickable(role = Role.Button) { nav.sheet = Sheet.Ask }
            .padding(horizontal = 18.dp).tag("ask.open"),
        Arrangement.spacedBy(10.dp), Alignment.CenterVertically,
    ) {
        Glyph(Glyphs.find)
        Words("Ask, find or schedule", Type.body, ink.muted, lines = 1)
    }
}

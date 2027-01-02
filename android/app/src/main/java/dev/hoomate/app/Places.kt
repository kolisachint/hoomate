package dev.hoomate.app

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Switch
import androidx.compose.material3.SwitchDefaults
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.rotate
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import dev.hoomate.core.ArtefactRow
import dev.hoomate.core.ChannelRow
import dev.hoomate.core.ChatRow
import dev.hoomate.core.FileKind
import dev.hoomate.core.Fresh
import dev.hoomate.core.GroupRow
import dev.hoomate.core.HomePage
import dev.hoomate.core.MenuNode
import dev.hoomate.core.PlaceId
import dev.hoomate.core.ScheduleRow
import dev.hoomate.core.StateMark
import dev.hoomate.core.Turn
import dev.hoomate.core.kindName

// The places: Home, Chat, Channels, Artefacts, and Scheduled over Home.

// ---- Home ----

/** From this many on, Home shows some and says how many more there are. */
private const val MANY_TURNS = 7
private const val SOME_TURNS = 5

/** What waits on the person first, then what is new, what works, and what runs next. */
@Composable
fun HomeView() {
    val store = LocalStore.current
    val nav = LocalNav.current
    PageScroll(null) {
        val home = store.home() ?: return@PageScroll
        PageHead(home.greeting, line = home.line) {
            RoundButton(Glyphs.gear, "Settings", "home.settings") { nav.open(Page.Settings) }
        }
        OfflineLine()
        home.morning?.let { QuietLine(it) }
        Turns(home.turns)
        NewForYou(home.fresh)
        Working(home)
        if (home.next.isNotEmpty()) {
            PartHead("Scheduled") { WordButton("See all", "home.scheduled") { nav.open(Page.Scheduled) } }
            CardList(home.next) { NextLine(it) }
        }
        Decided(home)
        // With nothing at all to show, Home says what it is for.
        if (home.turns.isEmpty() && home.fresh.isEmpty() && home.working.isEmpty() && home.next.isEmpty()) {
            QuietLine("What needs you shows here.", Modifier.padding(top = 10.dp))
            WordButton("Scheduled", "home.scheduled") { nav.open(Page.Scheduled) }
        }
    }
}

@Composable
private fun Turns(turns: List<Turn>) {
    if (turns.isEmpty()) return
    // The card that is open; the first one without a pick.
    var picked by rememberSaveable { mutableStateOf<String?>(null) }
    var all by rememberSaveable { mutableStateOf(false) }
    val open = (turns.firstOrNull { it.key == picked } ?: turns.first()).key
    val shown = turns.filterIndexed { i, t -> all || turns.size < MANY_TURNS || i < SOME_TURNS || t.key == open }
    PartHead("Your turn")
    for (turn in shown) if (turn.key == open) OpenTurn(turn) else ShutTurn(turn) { picked = turn.key }
    if (shown.size < turns.size) WordButton("Show ${turns.size - shown.size} more", "home.moreturns") { all = true }
}

@Composable
private fun OpenTurn(turn: Turn) {
    val nav = LocalNav.current
    Box(Modifier.tag("turn.card")) {
        TurnCard(turn) {
            Row(
                Modifier.fillMaxWidth().heightIn(min = 34.dp).clickable(role = Role.Button) {
                    nav.open(turn.taskId?.let { Page.Task(it) } ?: Page.Channel(turn.channelId))
                }.tag("turn.open"),
                Arrangement.spacedBy(7.dp), Alignment.CenterVertically,
            ) {
                Words("${turn.channelEmoji} ${turn.title}".trim(), Type.note, ink.muted, lines = 1, modifier = Modifier.weight(1f))
                Words(turn.age, Type.note, ink.faint)
                Chevron()
            }
        }
    }
}

@Composable
private fun ShutTurn(turn: Turn, open: () -> Unit) {
    Box(Modifier.card()) {
        Press("turn.shut", Modifier.row(), turn.taskId?.let { MenuNode.Task(it) }, onClick = open) {
            Mark(if (turn.stopped) StateMark.STOPPED else StateMark.NEEDS_YOU)
            Names(turn.question, turn.title)
            Words(turn.channelEmoji, Type.sub)
        }
    }
}

@Composable
private fun NewForYou(fresh: List<Fresh>) {
    val store = LocalStore.current
    val nav = LocalNav.current
    if (fresh.isEmpty()) return
    PartHead("New for you") { WordButton("Mark all as seen", "home.seen") { store.run { it.seenAll() } } }
    CardList(fresh) { item ->
        val artefact = item.artefact
        if (artefact != null) {
            ArtefactLine(artefact)
        } else {
            // A result that made no artefact: its words.
            Press("result.${item.taskId}", Modifier.row(), MenuNode.Task(item.taskId), onClick = { nav.open(Page.Task(item.taskId)) }) {
                KindTag("DONE", FileKind.OTHER)
                Names(item.text, item.detail, fresh = true)
                Chevron()
            }
        }
    }
}

@Composable
private fun Working(home: HomePage) {
    if (home.working.isEmpty()) return
    PartHead("Working now")
    CardList(home.working) { WorkLine(it) }
    if (home.moreWorking > 0u) QuietLine("${home.moreWorking} more")
}

@Composable
private fun Decided(home: HomePage) {
    if (home.decidedCount == 0u) return
    var show by rememberSaveable { mutableStateOf(false) }
    PartHead("Decided", home.decidedCount.toInt()) {
        WordButton(if (show) "Hide" else "Show", "home.decided") { show = !show }
    }
    if (show) {
        Column(Modifier.fillMaxWidth().card().padding(horizontal = 14.dp, vertical = 8.dp)) {
            for (item in home.decided) DecisionLine(item, withTask = true)
        }
    }
}

// ---- Chat ----

/** The person's chats, newest first, and a box to start one. */
@Composable
fun ChatView() {
    val store = LocalStore.current
    val nav = LocalNav.current
    val chats = store.live { it.chats(false) }.orEmpty()
    val old = store.live { it.chats(true) }.orEmpty()
    var all by rememberSaveable { mutableStateOf(false) }
    var showOld by rememberSaveable { mutableStateOf(false) }
    PageScroll(null, { MessageBox(BoxTarget.NewChat, "Ask anything") }) {
        PageHead(PlaceId.CHAT.word) { RoundButton(Glyphs.find, "Find", "chat.find") { nav.sheet = Sheet.Ask } }
        OfflineLine()
        if (chats.isEmpty()) {
            QuietLine("No chats yet")
        } else {
            val some = if (all || chats.size < 12) chats else chats.take(10)
            CardList(some) { ChatLine(it) }
            if (some.size < chats.size) WordButton("Show all ${chats.size}", "chat.all") { all = true }
        }
        if (old.isNotEmpty()) {
            PartHead("Archived", old.size) { WordButton(if (showOld) "Hide" else "Show", "chat.archived") { showOld = !showOld } }
            if (showOld) {
                CardList(old) { OldChat(it) }
                store.read { it.chatsNote() }?.let { Words(it, Type.note, ink.muted) }
            }
        }
    }
}

@Composable
private fun ChatLine(chat: ChatRow) {
    val nav = LocalNav.current
    Press("row.chat.${chat.name}", Modifier.row(), MenuNode.Channel(chat.id), onClick = { nav.open(Page.Channel(chat.id)) }) {
        Names(chat.name, chat.detail)
        Words(chat.age, Type.note, ink.faint)
    }
}

@Composable
private fun OldChat(chat: ChatRow) {
    val store = LocalStore.current
    Row(Modifier.row(), Arrangement.spacedBy(10.dp), Alignment.CenterVertically) {
        Names(chat.name, if (chat.age == "now") "Used just now" else "Used ${chat.age} ago")
        WordButton("Restore", "chat.restore") { store.read { it.channelEdit(chat.id) }?.let { store.save(it.copy(archived = false)) } }
    }
}

// ---- Channels ----

/** The groups with their channels. Edit gives every row its menu in sight. */
@Composable
fun ChannelsView() {
    val store = LocalStore.current
    val nav = LocalNav.current
    val groups = store.live { it.groups() }.orEmpty()
    PageScroll(null) {
        PageHead(PlaceId.CHANNELS.word) {
            WordButton(if (nav.arranging) "Done" else "Edit", "channels.edit") { nav.arranging = !nav.arranging }
        }
        // The laptop the channels are on.
        Row(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalAlignment = Alignment.CenterVertically) {
            Box(Modifier.size(7.dp).background(if (store.offline) ink.faint else ink.green, CircleShape))
            Words(store.read { it.hostName() }.orEmpty() + if (store.offline) ", offline" else "", Type.sub, ink.muted)
        }
        for (group in groups) Group(group)
        Row(Modifier.padding(top = 14.dp), Arrangement.spacedBy(10.dp)) {
            WideButton("New channel", Modifier.weight(1f), id = "new.channel") { nav.sheet = Sheet.NewChannel() }
            WideButton("New group", Modifier.weight(1f), id = "new.group") { nav.sheet = Sheet.NewGroup }
        }
    }
}

@Composable
private fun Group(group: GroupRow) {
    val store = LocalStore.current
    val nav = LocalNav.current
    val shut = group.id in store.shutGroups.split("\n") && !nav.arranging
    if (group.name.isNotEmpty()) {
        Box(Modifier.padding(top = 10.dp)) {
            Press(
                "group.${group.name}", Modifier.fillMaxWidth().heightIn(min = 44.dp), MenuNode.Group(group.id),
                onClick = {
                    val ids = store.shutGroups.split("\n").filter { it.isNotEmpty() }
                    store.shutGroups = (if (group.id in ids) ids - group.id else ids + group.id).joinToString("\n")
                },
            ) {
                Words("${group.emoji} ${group.name}".trim(), Type.sub, ink.muted, FontWeight.SemiBold, 1, modifier = Modifier.weight(1f))
                // A folded group still says that something in it waits.
                if (shut && group.waits > 0u) AmberCount(group.waits.toInt())
                if (nav.arranging) MoreButton(MenuNode.Group(group.id), "arrange.${group.name}")
                else Glyph(Glyphs.down, ink.faint, 16.dp, Modifier.rotate(if (shut) -90f else 0f), if (shut) "Show" else "Hide")
            }
        }
    }
    if (shut) return
    if (group.channels.isEmpty()) {
        Box(Modifier.card()) { Row(Modifier.row(), verticalAlignment = Alignment.CenterVertically) { QuietLine("No channels yet") } }
    } else {
        CardList(group.channels) { ChannelLine(it) }
    }
}

@Composable
private fun ChannelLine(channel: ChannelRow) {
    val nav = LocalNav.current
    Press("row.channel.${channel.name}", Modifier.row(), MenuNode.Channel(channel.id), onClick = { nav.open(Page.Channel(channel.id)) }) {
        Words(channel.emoji, Type.title)
        Names(channel.name, channel.detail)
        if (channel.waits > 0u) AmberCount(channel.waits.toInt())
        if (nav.arranging) MoreButton(MenuNode.Channel(channel.id), "arrange.${channel.name}")
    }
}

// ---- Artefacts ----

/** Everything that was made or added, by day or by channel; or one channel's. */
@Composable
fun ArtefactsView(channel: String?) {
    val store = LocalStore.current
    var kind by rememberSaveable { mutableStateOf<FileKind?>(null) }
    var byChannel by rememberSaveable { mutableStateOf(false) }
    var showRemoved by rememberSaveable { mutableStateOf(false) }
    val kinds = store.live(channel) { it.artefactKinds(channel) }.orEmpty()
    val picked = kind?.takeIf { it in kinds }
    val groups = store.live(channel, picked, byChannel) { it.artefactGroups(channel, picked, byChannel) }.orEmpty()
    val removed = store.live(channel) { it.removedArtefacts(channel) }.orEmpty()
    val place = channel?.let { id -> store.channel(id)?.let { "${it.emoji} ${it.name}".trim() } }.orEmpty()
    PageScroll(channel?.let { Page.Files(it) }) {
        PageHead(PlaceId.ARTEFACTS.word, line = place) { AddFilesButton(channel) }
        OfflineLine()
        if (kinds.size > 1 || (channel == null && groups.isNotEmpty())) {
            Row(Modifier.horizontalScroll(rememberScrollState()).padding(vertical = 4.dp), Arrangement.spacedBy(7.dp)) {
                if (kinds.size > 1) {
                    FilterChip("All", picked == null) { kind = null }
                    for (one in kinds) FilterChip(kindName(one), picked == one) { kind = if (picked == one) null else one }
                }
                if (channel == null) FilterChip("By channel", byChannel, Glyphs.channels) { byChannel = !byChannel }
            }
        }
        if (groups.isEmpty()) QuietLine(store.read { it.emptyArtefacts(channel != null) }.orEmpty())
        for (group in groups) {
            PartHead(group.title)
            CardList(group.rows) { ArtefactLine(it) }
        }
        if (removed.isNotEmpty()) {
            PartHead("Removed", removed.size) {
                WordButton(if (showRemoved) "Hide" else "Show", "artefacts.removed") { showRemoved = !showRemoved }
            }
            if (showRemoved) CardList(removed) { Gone(it) }
        }
    }
}

@Composable
private fun FilterChip(name: String, on: Boolean, icon: ImageVector? = null, tap: () -> Unit) {
    val color = if (on) ink.accent else ink.muted
    Row(
        Modifier.heightIn(min = 40.dp).clip(CircleShape).background(if (on) ink.selection else ink.card)
            .border(1.dp, if (on) Color.Transparent else ink.border, CircleShape)
            .clickable(role = Role.Checkbox, onClick = tap).semantics { selected = on }.padding(horizontal = 14.dp).tag("filter.$name"),
        Arrangement.spacedBy(5.dp), Alignment.CenterVertically,
    ) {
        if (icon != null) Glyph(icon, color, 16.dp)
        Words(name, Type.sub, color, FontWeight.Medium, lines = 1)
    }
}

@Composable
private fun Gone(row: ArtefactRow) {
    val store = LocalStore.current
    Row(Modifier.row(), Arrangement.spacedBy(12.dp), Alignment.CenterVertically) {
        KindTag(row.tag, row.kind, Modifier.alpha(0.6f))
        Names(row.name, row.detail, color = ink.muted)
        WordButton("Put back", "artefacts.putback") { store.tell { it.putBack(row.id) } }
    }
}

// ---- Scheduled ----

/** Everything that runs by itself, by when it runs. */
@Composable
fun ScheduledView() {
    val store = LocalStore.current
    val nav = LocalNav.current
    val groups = store.live { it.scheduleGroups() }.orEmpty()
    PageScroll(Page.Scheduled) {
        PageHead(PlaceId.SCHEDULED.word) {
            RoundButton(Glyphs.plus, "New schedule", "scheduled.new", ink.accent) {
                store.read { it.scheduleForm("", null, null) }?.let { nav.sheet = Sheet.Schedule(it) }
            }
        }
        OfflineLine()
        if (groups.isEmpty()) QuietLine("Nothing is scheduled.")
        for (group in groups) {
            PartHead(group.title)
            CardList(group.rows) { ScheduleLine(it) }
        }
    }
}

@Composable
private fun ScheduleLine(item: ScheduleRow) {
    val store = LocalStore.current
    val nav = LocalNav.current
    Column(Modifier.padding(horizontal = 14.dp, vertical = 8.dp)) {
        Row(horizontalArrangement = Arrangement.spacedBy(10.dp), verticalAlignment = Alignment.CenterVertically) {
            Row(
                Modifier.weight(1f).heightIn(min = 46.dp).clip(RoundedCornerShape(8.dp)).alpha(if (item.on) 1f else 0.6f)
                    .clickable(role = Role.Button) { editSchedule(store, nav, item.id) }.tag("schedule.${item.title}"),
                verticalAlignment = Alignment.CenterVertically,
            ) { Names(item.title, listOf(item.time, item.detail).filter { it.isNotEmpty() }.joinToString(" · "), lines = 2) }
            Flip(item.on, "On: ${item.title}", "schedule.on") { on -> store.tell { it.turnSchedule(item.id, on) } }
        }
        val last = item.lastArtefact
        val running = item.runningTask
        if (last != null) WordButton("Last result: ${last.name}", "schedule.last") { nav.open(Page.Artefact(last.id)) }
        else if (running != null) WordButton("Running now", "schedule.running") { nav.open(Page.Task(running)) }
    }
}

/** A switch in the app's colours. */
@Composable
fun Flip(on: Boolean, name: String, id: String, change: (Boolean) -> Unit) {
    Switch(
        on, change, Modifier.semantics { contentDescription = name }.tag(id),
        colors = SwitchDefaults.colors(
            checkedThumbColor = ink.onAccent, checkedTrackColor = ink.accent,
            uncheckedThumbColor = ink.faint, uncheckedTrackColor = ink.panel, uncheckedBorderColor = ink.border,
        ),
    )
}

package dev.hoomate.app

import androidx.compose.animation.core.LinearEasing
import androidx.compose.animation.core.RepeatMode
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.material3.HorizontalDivider
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.nestedscroll.NestedScrollConnection
import androidx.compose.ui.input.nestedscroll.NestedScrollSource
import androidx.compose.ui.input.nestedscroll.nestedScroll
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import dev.hoomate.core.Alive
import dev.hoomate.core.ArtefactRow
import dev.hoomate.core.ChannelInfo
import dev.hoomate.core.ContextKind
import dev.hoomate.core.FeedKind
import dev.hoomate.core.FeedLine
import dev.hoomate.core.MenuAction
import dev.hoomate.core.MenuNode
import dev.hoomate.core.SentFile
import dev.hoomate.core.StateMark
import dev.hoomate.core.TaskCard
import dev.hoomate.core.Turn

// A channel's or a chat's page, and the lines of its feed.

/** The task that a channel's box answers. */
data class Reply(val task: String, val title: String)

@Composable
fun ChannelView(id: String) {
    val store = LocalStore.current
    val page = Page.Channel(id)
    val channel = store.channel(id)
    if (channel == null || !channel.live) {
        PageScroll(page) {
            // A chat that was just started is on its way from the laptop.
            PageHead(if (channel == null) "Opening…" else "Archived")
            OfflineLine()
            if (channel != null) QuietLine("Restore it in Settings › Channels.")
        }
        return
    }
    var replyTo by remember { mutableStateOf<Reply?>(null) }
    CompositionLocalProvider(LocalChannel provides id) {
        Framed(page, {
            // Here it is seen wherever the feed stands.
            OfflineLine()
            MessageBox(if (channel.chat) BoxTarget.Chat(id) else BoxTarget.Channel(id), if (channel.chat) "Message" else "Message ${channel.name}", replyTo) { replyTo = it }
        }) { room -> Feed(channel, room) { replyTo = it } }
    }
}

@Composable
private fun Feed(channel: ChannelInfo, room: PaddingValues, reply: (Reply) -> Unit) {
    val store = LocalStore.current
    val lines = store.live(channel.id) { it.feed(channel.id).asReversed() }.orEmpty()
    // Read from its end: the newest line is the first item, at the bottom.
    val list = rememberLazyListState()
    val newest = lines.firstOrNull()
    val count = lines.size
    var before by remember { mutableStateOf(newest?.id to count) }
    LaunchedEffect(newest?.id, count) {
        // At the end new lines push the older ones up. Further back the page stays where it is, but
        // for what the person just wrote.
        val near = list.firstVisibleItemIndex <= (count - before.second).coerceAtLeast(0) + 1
        val mine = count > before.second && lines.take(count - before.second).any { it.kind is FeedKind.You }
        before = newest?.id to count
        if (near || mine) list.animateScrollToItem(0)
    }
    Box(Modifier.fillMaxSize().readsBack(list), Alignment.TopCenter) {
        LazyColumn(
            Modifier.widthIn(max = 720.dp).fillMaxSize(), list, room, reverseLayout = true,
            verticalArrangement = Arrangement.spacedBy(9.dp, Alignment.Top),
        ) {
            items(lines, { it.id }, { it.kind::class }) { line ->
                Box(Modifier.padding(horizontal = 16.dp)) { FeedRow(channel.id, line, reply) }
            }
            item("head") {
                Column(Modifier.padding(horizontal = 16.dp), Arrangement.spacedBy(4.dp)) {
                    Head(channel)
                    if (lines.isEmpty()) QuietLine(store.read { it.emptyFeed(channel.chat) }.orEmpty())
                }
            }
        }
    }
}

/** Tells the bar how far back the feed is read. */
@Composable
private fun Modifier.readsBack(list: LazyListState): Modifier {
    val nav = LocalNav.current
    val density = LocalDensity.current
    val watch = remember(list) {
        object : NestedScrollConnection {
            /** How far the words are from their end, in dp: a list knows no such number itself. */
            private var back = 0f
            override fun onPostScroll(consumed: Offset, available: Offset, source: NestedScrollSource): Offset {
                back += with(density) { consumed.y.toDp().value }
                if (!list.canScrollBackward) back = 0f
                back = back.coerceAtLeast(0f)
                val length = LENGTH
                nav.scrolled(length - back, length, feed = true, finger = true)
                return Offset.Zero
            }
        }
    }
    return nestedScroll(watch)
}

private const val LENGTH = 1_000_000f

@Composable
private fun Head(channel: ChannelInfo) {
    val nav = LocalNav.current
    // A chat's name is its first words, which stand under it, and the bar has it too.
    if (!channel.chat) PageHead(channel.name, channel.emoji, channel.description)
    WordButton(channel.contextLine, "channel.context") { nav.open(Page.Context(channel.id)) }
}

/** One line of a feed. */
@Composable
fun FeedRow(channel: String, line: FeedLine, reply: ((Reply) -> Unit)? = null) {
    val nav = LocalNav.current
    when (val kind = line.kind) {
        is FeedKind.Time -> Words(
            kind.text, Type.small, ink.faint, align = TextAlign.Center, modifier = Modifier.fillMaxWidth().padding(top = 8.dp),
        )
        is FeedKind.You -> You(channel, kind)
        is FeedKind.Say -> Say(channel, kind.text, kind.questionId, kind.pinned, kind.artefacts, kind.turn)
        is FeedKind.Thinking -> Row(horizontalArrangement = Arrangement.spacedBy(9.dp), verticalAlignment = Alignment.CenterVertically) {
            Thinking(kind.moving)
            if (kind.words.isNotEmpty()) Words(kind.words, Type.note, ink.muted)
        }
        is FeedKind.Task -> TaskCardView(kind.card, reply)
        is FeedKind.Schedule -> ScheduleCard(kind)
        is FeedKind.Offer -> Offer(channel, line.id, kind)
        is FeedKind.Fresh -> Fresh(channel, kind)
        is FeedKind.Quiet -> Words(
            kind.text, Type.note, ink.faint, align = TextAlign.Center,
            modifier = Modifier.fillMaxWidth()
                .then(if (kind.taskId.isEmpty()) Modifier else Modifier.clickable { nav.open(Page.Task(kind.taskId)) })
                .padding(vertical = 7.dp),
        )
    }
}

/** A speech bubble: the person's on the right, the agent's on the left. */
@Composable
private fun Modifier.bubble(mine: Boolean): Modifier =
    clip(RoundedCornerShape(17.dp, 17.dp, if (mine) 5.dp else 17.dp, if (mine) 17.dp else 5.dp))
        .background(if (mine) ink.selection else ink.surface).padding(horizontal = 13.dp, vertical = 9.dp)

@Composable
private fun You(channel: String, said: FeedKind.You) {
    val store = LocalStore.current
    val nav = LocalNav.current
    Column(Modifier.fillMaxWidth().padding(start = 48.dp), Arrangement.spacedBy(5.dp), Alignment.End) {
        if (said.text.isNotEmpty() || said.to.isNotEmpty()) {
            Column(Modifier.bubble(true)) {
                if (said.to.isNotEmpty()) Words("To: ${said.to}", Type.small, ink.muted, lines = 1)
                if (said.text.isNotEmpty()) SelectionContainer { Words(said.text) }
            }
        }
        for (file in said.files) SentChip(file) { nav.openFile(file.path, channel, store) }
    }
}

@Composable
private fun SentChip(file: SentFile, open: () -> Unit) {
    Row(
        Modifier.heightIn(min = 38.dp).clip(CircleShape).background(ink.card).border(1.dp, ink.border, CircleShape)
            .clickable(role = Role.Button, onClick = open).padding(horizontal = 12.dp).tag("sent.${file.name}"),
        Arrangement.spacedBy(6.dp), Alignment.CenterVertically,
    ) {
        Glyph(if (file.picture) Glyphs.picture else Glyphs.attach, ink.muted, 17.dp)
        Words(file.name, Type.note, lines = 1)
    }
}

@Composable
private fun Say(channel: String, text: String, question: String, pinned: Boolean, artefacts: List<ArtefactRow>, turn: Turn?) {
    Column(Modifier.fillMaxWidth().padding(end = 12.dp), Arrangement.spacedBy(7.dp)) {
        if (text.isNotEmpty()) {
            Row(verticalAlignment = Alignment.Bottom) {
                val node = if (question.isEmpty()) null else MenuNode.Talk(channel, question)
                Held(node, Modifier.weight(1f, fill = false)) { RichText(text, modifier = Modifier.bubble(false)) }
                if (node != null) PinButton(channel, ContextKind.TALK, question, pinned)
            }
        }
        if (artefacts.isNotEmpty()) CardList(artefacts) { ArtefactLine(it) }
        if (turn != null) TurnCard(turn)
    }
}

/** What a long press brings a menu on, with words that may hold links. */
@Composable
private fun Held(node: MenuNode?, modifier: Modifier, tap: (() -> Unit)? = null, id: String = "said", content: @Composable () -> Unit) {
    if (node == null) Box(modifier) { content() }
    else Box(modifier) { Press(id, Modifier, node, onClick = { tap?.invoke() }) { content() } }
}

@Composable
private fun ScheduleCard(line: FeedKind.Schedule) {
    val store = LocalStore.current
    val nav = LocalNav.current
    Box(Modifier.card()) {
        Press("feed.schedule", Modifier.row(), enabled = line.scheduleId.isNotEmpty(), onClick = { editSchedule(store, nav, line.scheduleId) }) {
            Glyph(Glyphs.clock, ink.accent)
            Names(line.title, line.detail, lines = 2)
            if (line.scheduleId.isNotEmpty()) Words("Edit", Type.note, ink.accent)
        }
    }
}

/** What a chat can't do goes to a channel. */
@Composable
private fun Offer(chat: String, message: String, offer: FeedKind.Offer) {
    val store = LocalStore.current
    val nav = LocalNav.current
    Column(Modifier.padding(end = 24.dp), Arrangement.spacedBy(8.dp)) {
        RichText(offer.text, modifier = Modifier.bubble(false))
        if (offer.settled.isNotEmpty()) {
            Words(offer.settled, Type.note, ink.faint)
            return@Column
        }
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            if (offer.channelId.isNotEmpty()) {
                WideButton("Do it in ${offer.channelName}", Modifier.weight(1f), Look.Main, "offer.take") {
                    if (store.tell { it.takeOffer(chat, message, offer.channelId) }) nav.open(Page.Channel(offer.channelId))
                }
            }
            WideButton("Another channel", Modifier.weight(1f), id = "offer.other") { nav.sheet = Sheet.HandOver(chat, message) }
        }
    }
}

@Composable
private fun Fresh(channel: String, line: FeedKind.Fresh) {
    val store = LocalStore.current
    val nav = LocalNav.current
    Column(Modifier.fillMaxWidth().padding(vertical = 8.dp), Arrangement.spacedBy(2.dp), Alignment.CenterHorizontally) {
        HorizontalDivider(Modifier, 1.dp, ink.border)
        Words(line.text, Type.note, ink.muted, align = TextAlign.Center, modifier = Modifier.padding(top = 8.dp))
        Row(horizontalArrangement = Arrangement.spacedBy(18.dp)) {
            if (line.checkpointId.isNotEmpty()) {
                WordButton("Go back", "fresh.back") {
                    store.tell { it.act(MenuNode.Checkpoint(channel, line.checkpointId), MenuAction.GO_BACK) }
                }
            }
            if (line.see) WordButton("See", "fresh.see") { nav.open(Page.Context(channel)) }
        }
    }
}

/** Three dots while the agent works out an answer. They move only while it does something. */
@Composable
private fun Thinking(moving: Boolean) {
    val says = if (moving) "Working on it" else "Waiting for an answer"
    Row(
        Modifier.bubble(false).padding(vertical = 5.dp).semantics { contentDescription = says }.tag("thinking"),
        Arrangement.spacedBy(5.dp),
    ) {
        if (moving) {
            val run = rememberInfiniteTransition(label = "dots")
            for (i in 0..2) {
                val on by run.animateFloat(
                    0.35f, 1f, infiniteRepeatable(tween(600, i * 180, LinearEasing), RepeatMode.Reverse), label = "dot",
                )
                Box(Modifier.size(6.dp).graphicsLayer { alpha = on }.background(ink.muted, CircleShape))
            }
        } else {
            repeat(3) { Box(Modifier.size(6.dp).alpha(0.35f).background(ink.muted, CircleShape)) }
        }
    }
}

/** Keeps something in the context when the person starts fresh, or lets it go. */
@Composable
fun PinButton(channel: String, kind: ContextKind, id: String, on: Boolean) {
    val store = LocalStore.current
    RoundButton(Glyphs.pin, if (on) "Unpin" else "Pin", "pin", if (on) ink.accent else ink.faint, 40.dp, 18.dp) {
        store.tell { it.pin(channel, kind, id, !on) }
    }
}

/** One task in the feed. It changes in place: at work, a question, stopped, or its result. */
@Composable
fun TaskCardView(card: TaskCard, reply: ((Reply) -> Unit)?) {
    val nav = LocalNav.current
    val node = MenuNode.Task(card.taskId)
    val open = { nav.open(Page.Task(card.taskId)) }
    val answer: @Composable () -> Unit = {
        if (reply != null) {
            RoundButton(Glyphs.reply, "Reply to this task", "task.reply", ink.faint, 40.dp, 18.dp) {
                reply(Reply(card.taskId, card.title.ifEmpty { "this task" }))
            }
        }
    }
    val turn = card.turn
    Box(Modifier.tag("task.card")) {
        when {
            turn != null -> TurnCard(turn) {
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Box(Modifier.weight(1f)) {
                        Press("task.open", Modifier.fillMaxWidth().heightIn(min = 36.dp), node, onClick = open) {
                            Mark(card.mark)
                            Words(card.title.ifEmpty { if (turn.stopped) "Stopped" else "Needs you" }, Type.note, ink.muted, lines = 1)
                        }
                    }
                    answer()
                }
            }
            card.mark == StateMark.WORKING || card.mark == StateMark.STUCK || card.mark == StateMark.IN_LINE -> Box(Modifier.card()) {
                Press("task.open", Modifier.row(), node, onClick = open) {
                    if (card.mark == StateMark.IN_LINE) Glyph(Glyphs.clock, ink.faint, 21.dp)
                    else ProgressRing(card.progress.part, ink.of(card.live?.alive ?: Alive.WORKING))
                    if (card.title.isEmpty()) Names(card.line, "") else Names(card.title, card.line, lines = 2)
                    Words(card.progress.short, Type.note, ink.faint)
                }
            }
            else -> Column(Modifier.padding(end = 12.dp), Arrangement.spacedBy(7.dp)) {
                Row(verticalAlignment = Alignment.Bottom) {
                    Held(node, Modifier.weight(1f, fill = false), open, "task.open") {
                        Column(Modifier.bubble(false), Arrangement.spacedBy(3.dp)) {
                            if (card.title.isNotEmpty()) Words(card.title, weight = FontWeight.SemiBold)
                            RichText(card.line)
                        }
                    }
                    answer()
                }
                if (card.artefacts.isNotEmpty()) CardList(card.artefacts) { ArtefactLine(it) }
            }
        }
    }
}

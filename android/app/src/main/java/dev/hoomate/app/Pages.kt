package dev.hoomate.app

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import dev.hoomate.core.Alive
import dev.hoomate.core.CheckpointRow
import dev.hoomate.core.ContextKind
import dev.hoomate.core.ContextRow
import dev.hoomate.core.FileKind
import dev.hoomate.core.Live
import dev.hoomate.core.MenuAction
import dev.hoomate.core.MenuNode
import dev.hoomate.core.StateMark
import dev.hoomate.core.StepMark
import dev.hoomate.core.StepRow
import dev.hoomate.core.TaskPage
import dev.hoomate.core.documentIsHtml
import dev.hoomate.core.documentIsSvg
import dev.hoomate.core.documentName
import dev.hoomate.core.documentReadsAsPage

// A task, an artefact, and a context: each fills the screen.

// ---- a task ----

@Composable
fun TaskView(id: String) {
    val store = LocalStore.current
    val page = Page.Task(id)
    val task = store.live(id) { it.taskPage(id) }
    if (task == null) {
        PageScroll(page) {
            PageHead("Task")
            QuietLine("This task is gone.")
        }
        return
    }
    CompositionLocalProvider(LocalChannel provides task.channelId) {
        PageScroll(page, { MessageBox(BoxTarget.Task(id), task.hint) }) {
            PageHead(task.title, small = true)
            State(task)
            OfflineLine()
            Now(task)
            if (task.artefacts.isNotEmpty()) CardList(task.artefacts) { ArtefactLine(it) }
            if (task.steps.isNotEmpty() || task.earlier.isNotEmpty()) Steps(task)
            if (task.decisions.isNotEmpty()) {
                PartHead("Decisions")
                for (item in task.decisions) DecisionLine(item)
            }
            if (task.messages.isNotEmpty()) {
                PartHead("Messages")
                for (line in task.messages) FeedRow(task.channelId, line)
            }
        }
    }
}

@Composable
private fun State(task: TaskPage) {
    val store = LocalStore.current
    val nav = LocalNav.current
    Row(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalAlignment = Alignment.CenterVertically) {
        Mark(task.mark)
        val color = when (task.mark) {
            StateMark.NEEDS_YOU, StateMark.STUCK -> ink.amber
            StateMark.STOPPED -> ink.red
            StateMark.WORKING, StateMark.IN_LINE -> ink.accent
            else -> ink.muted
        }
        Words(task.word, Type.sub, color, FontWeight.SemiBold, modifier = Modifier.tag("task.state"))
        if (task.schedule.isNotEmpty()) WordButton("· ${task.schedule}", "task.schedule") { editSchedule(store, nav, task.scheduleId) }
    }
}

/** What matters now: the question, the stop, the result, or the step it is on. */
@Composable
private fun Now(task: TaskPage) {
    val store = LocalStore.current
    fun act(action: MenuAction) = store.tell { it.act(MenuNode.Task(task.taskId), action) }
    val turn = task.turn
    when {
        turn != null -> TurnCard(turn)
        task.dropped -> Column(Modifier.fillMaxWidth().card().padding(14.dp), Arrangement.spacedBy(10.dp)) {
            Words("You dropped this.", Type.head)
            WideButton("Pick it up again", Modifier.fillMaxWidth(), Look.Main, "task.pickup") { act(MenuAction.RESUME) }
        }
        task.mark == StateMark.WORKING || task.mark == StateMark.STUCK || task.mark == StateMark.IN_LINE -> {
            var activity by rememberSaveable { mutableStateOf(false) }
            Column(Modifier.fillMaxWidth().card().padding(14.dp), Arrangement.spacedBy(8.dp)) {
                Row(horizontalArrangement = Arrangement.spacedBy(11.dp), verticalAlignment = Alignment.CenterVertically) {
                    if (task.mark == StateMark.IN_LINE) Glyph(Glyphs.clock, ink.faint)
                    else ProgressRing(task.progress.part, ink.of(task.live?.alive ?: Alive.WORKING))
                    Words(task.line, weight = FontWeight.SemiBold, modifier = Modifier.weight(1f))
                    WideButton("Stop", look = Look.Danger, id = "task.stop") { act(MenuAction.STOP) }
                }
                task.live?.let { HowItIs(it, ::act) }
                if (task.activity.isNotEmpty()) {
                    if (activity) for (line in task.activity) Words(line, Type.note, ink.muted)
                    WordButton(if (activity) "Hide activity" else "Show activity", "task.activity") { activity = !activity }
                }
            }
        }
        else -> RichText(task.line, modifier = Modifier.tag("task.result"))
    }
}

/** How its agent is, how long it runs, and what helps with one that says nothing. */
@Composable
private fun HowItIs(live: Live, act: (MenuAction) -> Boolean) {
    Column {
        // Empty when the line above says what it does.
        if (live.words.isNotEmpty()) Words(live.words, Type.note, if (live.alive == Alive.STUCK) ink.amber else ink.muted, modifier = Modifier.tag("task.live"))
        if (live.time.isNotEmpty()) Words(live.time, Type.note, ink.faint)
    }
    if (live.ask) {
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            WideButton("Check", id = "task.check") { act(MenuAction.CHECK) }
            WideButton("Retry this step", id = "task.retry") { act(MenuAction.RESUME) }
        }
    }
}

@Composable
private fun Steps(task: TaskPage) {
    var show by rememberSaveable { mutableStateOf(false) }
    Row(
        Modifier.padding(top = 12.dp).fillMaxWidth().heightIn(min = 44.dp).clip(RoundedCornerShape(10.dp))
            .clickable(role = Role.Button) { show = !show }.tag("task.steps"),
        Arrangement.spacedBy(9.dp), Alignment.CenterVertically,
    ) {
        Words("Steps", Type.sub, ink.muted, FontWeight.SemiBold)
        Box(Modifier.width(90.dp).height(4.dp).clip(CircleShape).background(ink.border)) {
            Box(Modifier.fillMaxWidth(task.progress.part.coerceIn(0f, 1f)).height(4.dp).background(ink.accent))
        }
        Words("${task.progress.done} of ${task.progress.total}", Type.note, ink.faint, modifier = Modifier.weight(1f))
        Words(if (show) "Hide" else "Show", Type.sub, ink.accent, FontWeight.Medium)
    }
    if (!show) return
    StepRows(task.steps)
    task.earlier.forEachIndexed { index, plan ->
        Words(if (task.earlier.size == 1) "Earlier plan" else "Earlier plan ${index + 1}", Type.note, ink.faint, modifier = Modifier.padding(top = 6.dp))
        StepRows(plan, 0.75f)
    }
}

@Composable
private fun StepRows(steps: List<StepRow>, seen: Float = 1f) {
    Column(Modifier.alpha(seen), Arrangement.spacedBy(7.dp)) {
        for (step in steps) {
            Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                when (step.mark) {
                    StepMark.DONE -> Glyph(Glyphs.check, ink.green, 18.dp, name = "Done")
                    StepMark.DOING -> Glyph(Glyphs.dot, ink.accent, 18.dp, name = "Now")
                    StepMark.TO_DO -> Glyph(Glyphs.circle, ink.faint, 18.dp, name = "To do")
                    StepMark.STOPPED -> Glyph(Glyphs.close, ink.red, 18.dp, name = "Stopped")
                }
                Words(step.text, Type.sub, if (step.mark == StepMark.TO_DO) ink.muted else ink.text)
            }
        }
    }
}

// ---- an artefact ----

/** An artefact, full screen, to look at. The bar has Back, its name, ask and its options. */
@Composable
fun ArtefactView(id: String) {
    val store = LocalStore.current
    val nav = LocalNav.current
    val page = Page.Artefact(id)
    val info = store.artefact(id)
    if (info == null) {
        PageScroll(page) {
            PageHead("Artefact")
            QuietLine("It was removed.")
        }
        return
    }
    CompositionLocalProvider(LocalChannel provides info.channelId) {
        // The box only opens when it is asked for: looking comes first.
        Framed(page, if (nav.asking != id) null else { { AskAbout(id, info.channelId) } }) { room ->
            // A new version, or a move, reads the file again.
            DocumentBody(info.channelId, info.path, info.version, id, room)
        }
    }
}

/** What was asked about it, over the box. */
@Composable
private fun AskAbout(id: String, channel: String) {
    val store = LocalStore.current
    val lines = store.live(id) { it.artefactTalk(id) }.orEmpty()
    Column(Modifier.widthIn(max = 720.dp), Arrangement.spacedBy(6.dp)) {
        if (lines.isNotEmpty()) {
            val scroll = rememberScrollState(Int.MAX_VALUE)
            LaunchedEffect(lines.size) { scroll.animateScrollTo(scroll.maxValue) }
            Column(
                Modifier.fillMaxWidth().heightIn(max = 220.dp).floating(RoundedCornerShape(20.dp)).verticalScroll(scroll).padding(12.dp),
                Arrangement.spacedBy(8.dp),
            ) { for (line in lines) FeedRow(channel, line) }
        }
        MessageBox(BoxTarget.Artefact(id), "Ask about this, or for a change", takesFocus = true)
    }
}

/** A file that was sent and is no artefact. */
@Composable
fun FileView(channel: String, path: String) {
    Framed(Page.File(channel, path)) { room -> DocumentBody(channel, path, 0u, null, room) }
}

/** A file's words, page, table, picture or video, to look at. The laptop reads it. */
@Composable
private fun DocumentBody(channel: String, path: String, version: UInt, artefact: String?, room: PaddingValues) {
    val store = LocalStore.current
    val name = documentName(path)
    LaunchedEffect(channel, path, version, store.offline) {
        // Once more when the laptop is back, for a file that could not come.
        val here = store.document?.takeIf { it.channel == channel && it.path == path }?.state
        if (here == null || here !is OpenedDocument.State.Ready || !store.offline) store.openDocument(channel, path, artefact)
    }
    DisposableEffect(channel, path) { onDispose { store.closeDocument(channel, path) } }
    val doc = store.document?.takeIf { it.channel == channel && it.path == path }
    when (val state = doc?.state) {
        is OpenedDocument.State.Ready -> when {
            documentIsHtml(path) || documentIsSvg(path) -> WebPage(channel, path, state.text, room)
            documentReadsAsPage(path) -> ReaderPage(channel, path, state.text, room)
            else -> {
                val scroll = rememberScrollState()
                Reads(scroll)
                SelectionContainer(Modifier.verticalScroll(scroll)) {
                    Words(state.text, Type.code, modifier = Modifier.fillMaxWidth().padding(room).padding(16.dp).tag("document.text"))
                }
            }
        }
        is OpenedDocument.State.Picture -> PictureView(state.bytes, name, room)
        is OpenedDocument.State.Video -> VideoView(state.file, room)
        is OpenedDocument.State.Refused -> DocumentNote("$name can't be opened. ${state.reason}", room)
        OpenedDocument.State.Loading, null -> DocumentNote("Opening $name…", room)
    }
}

@Composable
fun DocumentNote(text: String, room: PaddingValues) {
    Box(Modifier.fillMaxSize().padding(room).padding(16.dp)) { QuietLine(text, Modifier.tag("document.note")) }
}

// ---- a context ----

/**
 * What an agent remembers: what always stays, what is pinned, this conversation, and the
 * checkpoints to go back to.
 */
@Composable
fun ContextView(channel: String) {
    val store = LocalStore.current
    val nav = LocalNav.current
    val info = store.channel(channel)
    fun act(action: MenuAction) = store.tell { it.act(MenuNode.Channel(channel), action) }
    PageScroll(Page.Context(channel)) {
        PageHead("Context", line = "${info?.emoji.orEmpty()} ${info?.name.orEmpty()}".trim())
        OfflineLine()
        val page = store.live(channel) { it.contextPage(channel) } ?: return@PageScroll
        QuietLine(page.about)
        Row(Modifier.padding(top = 4.dp), Arrangement.spacedBy(8.dp)) {
            WideButton("Start fresh", Modifier.weight(1f), Look.Main, "context.fresh", page.talk.isNotEmpty()) { act(MenuAction.START_FRESH) }
            WideButton("Checkpoint", Modifier.weight(1f), id = "context.save", enabled = page.talk.isNotEmpty() || page.pinned.isNotEmpty()) {
                act(MenuAction.SAVE_CHECKPOINT)
            }
        }
        PartHead("Always")
        Box(Modifier.card()) {
            Press("context.instructions", Modifier.row(), onClick = { nav.open(Page.Instructions(channel)) }) {
                Glyph(Glyphs.gear, ink.faint, 22.dp)
                Names("Instructions", "What the agent is told every time")
                Chevron()
            }
        }
        PartHead("Pinned", page.pinned.size.takeIf { it > 0 })
        if (page.pinned.isEmpty()) QuietLine(page.pinHint) else CardList(page.pinned) { Remembered(channel, it) }
        if (page.talk.isNotEmpty()) {
            PartHead("This conversation", page.talk.size)
            CardList(page.talk) { Remembered(channel, it) }
        }
        if (page.checkpoints.isNotEmpty()) {
            PartHead("Checkpoints", page.checkpoints.size)
            CardList(page.checkpoints) { Checkpoint(channel, it) }
        }
    }
}

@Composable
private fun Remembered(channel: String, item: ContextRow) {
    val store = LocalStore.current
    val nav = LocalNav.current
    Row(Modifier.heightIn(min = 54.dp), verticalAlignment = Alignment.CenterVertically) {
        Box(Modifier.weight(1f)) {
            Press(
                "context.${item.title}", Modifier.fillMaxWidth().heightIn(min = 54.dp).padding(start = 14.dp, top = 8.dp, bottom = 8.dp),
                enabled = item.opens,
                onClick = {
                    when (item.kind) {
                        ContextKind.TASK -> nav.open(Page.Task(item.id))
                        ContextKind.ARTEFACT -> nav.open(Page.Artefact(item.id))
                        ContextKind.TALK -> {}
                    }
                },
            ) {
                val mark = item.mark
                when {
                    mark != null -> Mark(mark)
                    item.tag.isNotEmpty() -> KindTag(item.tag, store.artefact(item.id)?.row?.kind ?: FileKind.OTHER)
                    else -> Glyph(Glyphs.chat, ink.faint, 20.dp)
                }
                Names(item.title, item.detail)
            }
        }
        PinButton(channel, item.kind, item.id, item.pinned)
        RoundButton(Glyphs.close, "Remove from context", "context.forget", ink.faint, 42.dp, 17.dp) {
            store.tell { it.forget(channel, item.kind, item.id) }
        }
    }
}

@Composable
private fun Checkpoint(channel: String, item: CheckpointRow) {
    val store = LocalStore.current
    val node = MenuNode.Checkpoint(channel, item.id)
    Row(Modifier.heightIn(min = 54.dp).padding(start = 14.dp), Arrangement.spacedBy(8.dp), Alignment.CenterVertically) {
        Glyph(Glyphs.bookmark, ink.faint, 20.dp)
        Names(item.name, item.detail)
        WordButton("Go back", "checkpoint.back") { store.tell { it.act(node, MenuAction.GO_BACK) } }
        MoreButton(node)
    }
}

package dev.hoomate.app

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.DropdownMenu
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp
import dev.hoomate.core.FileToSend
import dev.hoomate.core.Rule
import dev.hoomate.core.WhoDecides
import dev.hoomate.core.checkFiles
import dev.hoomate.core.filesCantWait
import dev.hoomate.core.isPicture
import dev.hoomate.core.offlineLine
import dev.hoomate.core.whoDecidesLabel
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

/** Where a box's words go. */
sealed interface BoxTarget {
    data object NewChat : BoxTarget
    data class Chat(val id: String) : BoxTarget
    data class Channel(val id: String) : BoxTarget
    data class Task(val id: String) : BoxTarget
    data class Artefact(val id: String) : BoxTarget

    /** The key its draft is kept under. */
    val draft: String
        get() = when (this) {
            NewChat -> "new"
            is Chat -> id
            is Channel -> id
            is Task -> "task:$id"
            is Artefact -> "artefact:$id"
        }
}

/** What the person chose about the time in a box, over what the words say. */
private sealed interface When {
    data object Words : When
    data object Now : When
    data class At(val rule: Rule) : When
}

/**
 * The box: ＋, the words, the clock in a channel, and Send. Words with a time in them ("every
 * weekday at 7, …") show the time over the box, and Send schedules them.
 */
@Composable
fun MessageBox(
    to: BoxTarget, hint: String, replyTo: Reply? = null, takesFocus: Boolean = false, setReply: (Reply?) -> Unit = {},
) {
    val store = LocalStore.current
    val nav = LocalNav.current
    val focus = remember { FocusRequester() }
    val files = remember(to) { mutableStateListOf<FileToSend>() }
    var at by remember(to) { mutableStateOf<When>(When.Words) }
    var who by remember(to) { mutableStateOf(WhoDecides.AUTO) }
    var focused by remember { mutableStateOf(false) }
    val text = store.drafts[to.draft].orEmpty()
    val words = text.trim()
    val canSend = words.isNotEmpty() || files.isNotEmpty()

    // Only a channel schedules and has a choice of who decides, and not while a task is answered.
    val channel = (to as? BoxTarget.Channel)?.id?.takeIf { replyTo == null }
    val found = if (channel == null) null else store.live(words) { it.timeIn(words) }
    // When the words go out: what the person chose, else the time they wrote.
    val rule = if (channel == null) null else when (val w = at) {
        When.Words -> found?.rule
        When.Now -> null
        is When.At -> w.rule
    }

    fun clear() {
        store.drafts.remove(to.draft)
        files.clear()
        at = When.Words
        who = WhoDecides.AUTO
        setReply(null)
    }

    fun send() {
        if (!canSend) return
        if (store.offline) return store.say(offlineLine())
        val sent = files.toList()
        val done = when (to) {
            BoxTarget.NewChat -> {
                val id = store.startChat(words, sent) ?: return
                clear()
                return nav.open(Page.Channel(id))
            }
            is BoxTarget.Chat -> store.run { it.write(to.id, words, null, WhoDecides.AUTO, sent) }
            is BoxTarget.Channel -> if (rule != null) {
                if (sent.isNotEmpty()) return store.say(filesCantWait())
                val rest = found?.rest.orEmpty().ifEmpty { words }
                store.tell { it.schedule(null, to.id, rest, rule, true) }
            } else {
                // Words for a task need no choice of who decides: the task is there.
                store.run { it.write(to.id, words, replyTo?.task, if (replyTo == null) who else WhoDecides.AUTO, sent) }
            }
            is BoxTarget.Task -> store.run { it.reply(to.id, words, sent) }
            is BoxTarget.Artefact -> store.run { it.askArtefact(to.id, words) }
        }
        if (done) clear()
    }

    LaunchedEffect(replyTo, takesFocus) { if (replyTo != null || takesFocus) focus.requestFocus() }

    Column(Modifier.widthIn(max = 720.dp).fillMaxWidth(), Arrangement.spacedBy(7.dp)) {
        if (replyTo != null) BoxChip("To: ${replyTo.title}", Glyphs.reply, "Don't reply to this task", "box.reply") { setReply(null) }
        if (files.isNotEmpty()) {
            Row(Modifier.horizontalScroll(rememberScrollState()), Arrangement.spacedBy(6.dp)) {
                for (file in files.toList()) {
                    BoxChip(file.name, if (isPicture(file.name)) Glyphs.picture else Glyphs.attach, "Remove ${file.name}", "box.file") { files.remove(file) }
                }
            }
        }
        if (rule != null) {
            BoxChip(store.read { it.ruleLabel(rule) }.orEmpty(), Glyphs.clock, "Send now instead", "box.when") { at = When.Now }
        } else if (channel != null && who != WhoDecides.AUTO) {
            BoxChip(whoDecidesLabel(who), Glyphs.person, whoDecidesLabel(WhoDecides.AUTO), "box.who") { who = WhoDecides.AUTO }
        }
        val shape = RoundedCornerShape(26.dp)
        Row(
            Modifier.fillMaxWidth().floating(shape).then(if (focused) Modifier.border(1.dp, ink.accent, shape) else Modifier)
                .padding(horizontal = 3.dp),
            verticalAlignment = Alignment.Bottom,
        ) {
            if (to is BoxTarget.Artefact) Spacer(Modifier.width(12.dp))
            else AddButton(files, channel?.let { who }, { who = it })
            WordsField(
                text, if (replyTo == null) hint else "Reply to the task",
                Modifier.weight(1f).focusRequester(focus).onFocusChanged { focused = it.isFocused }.padding(vertical = 13.dp).tag("box.field"),
                lines = 6,
            ) {
                if (it.isEmpty()) {
                    store.drafts.remove(to.draft)
                    at = When.Words
                } else store.drafts[to.draft] = it
            }
            if (channel != null) {
                ClockButton(rule != null, { at = When.At(it) }) {
                    store.read { it.scheduleForm(found?.rest.orEmpty().ifEmpty { words }, channel, rule) }
                        ?.let { nav.sheet = Sheet.Schedule(it, fromBox = channel) }
                }
            }
            SendButton(canSend, rule != null) { send() }
        }
    }
}

@Composable
private fun SendButton(can: Boolean, later: Boolean, send: () -> Unit) {
    Box(
        Modifier.size(46.dp, 48.dp).clip(CircleShape).clickable(can, role = Role.Button, onClick = send).tag("box.send"), Alignment.Center,
    ) {
        Box(Modifier.size(36.dp).clip(CircleShape).background(if (can) ink.accent else ink.surface), Alignment.Center) {
            Glyph(if (later) Glyphs.check else Glyphs.send, if (can) ink.onAccent else ink.faint, 20.dp, name = if (later) "Schedule it" else "Send")
        }
    }
}

/** Words that are typed, with a hint while there are none. */
@Composable
fun WordsField(
    text: String, hint: String, modifier: Modifier = Modifier, lines: Int = 1, style: TextStyle = Type.body, plain: Boolean = false,
    done: ImeAction = ImeAction.Default, onDone: () -> Unit = {}, change: (String) -> Unit,
) {
    val focus = LocalFocusManager.current
    BasicTextField(
        text, change, modifier, textStyle = style.copy(color = ink.text), cursorBrush = SolidColor(ink.accent),
        singleLine = lines == 1, maxLines = lines,
        keyboardOptions = KeyboardOptions(
            capitalization = if (plain) KeyboardCapitalization.None else KeyboardCapitalization.Sentences,
            autoCorrectEnabled = !plain, keyboardType = if (plain) KeyboardType.Uri else KeyboardType.Text, imeAction = done,
        ),
        keyboardActions = KeyboardActions {
            onDone()
            focus.clearFocus()
        },
        decorationBox = { field ->
            Box {
                if (text.isEmpty()) Words(hint, style, ink.faint, lines = if (lines == 1) 1 else 2)
                field()
            }
        },
    )
}

@Composable
private fun BoxChip(words: String, icon: ImageVector, off: String, id: String, drop: () -> Unit) {
    Row(Modifier.floating(CircleShape).padding(start = 12.dp).tag(id), Arrangement.spacedBy(6.dp), Alignment.CenterVertically) {
        Glyph(icon, ink.accent, 17.dp)
        Words(words, Type.note, weight = FontWeight.Medium, lines = 1, modifier = Modifier.widthIn(max = 240.dp))
        RoundButton(Glyphs.close, off, "$id.off", ink.muted, 38.dp, 15.dp, onClick = drop)
    }
}

/** ＋: files and photos, and in a channel who decides how the ask runs. */
@Composable
private fun AddButton(files: MutableList<FileToSend>, who: WhoDecides?, decide: (WhoDecides) -> Unit) {
    val store = LocalStore.current
    var open by remember { mutableStateOf(false) }
    fun pick(photos: Boolean) {
        open = false
        store.sys.pick(photos) { picked -> store.take(picked, files.toList()) { files += it } }
    }
    Box {
        RoundButton(Glyphs.plus, "Add", "box.add", ink.muted, 46.dp) { open = true }
        DropdownMenu(open, { open = false }, shape = RoundedCornerShape(14.dp), containerColor = ink.card) {
            MenuRow("Photos", Glyphs.picture) { pick(true) }
            MenuRow("Files", Glyphs.attach) { pick(false) }
            if (who != null) {
                for (one in listOf(WhoDecides.AUTO, WhoDecides.ANSWER, WhoDecides.TASK)) {
                    MenuRow(whoDecidesLabel(one), if (one == who) Glyphs.check else null) {
                        decide(one)
                        open = false
                    }
                }
            }
        }
    }
}

/** When the words go out: this evening, tomorrow, weekdays, or a time of one's own. */
@Composable
private fun ClockButton(on: Boolean, choose: (Rule) -> Unit, pick: () -> Unit) {
    val store = LocalStore.current
    var open by remember { mutableStateOf(false) }
    Box {
        RoundButton(Glyphs.clock, "When", "box.clock", if (on) ink.accent else ink.muted, 44.dp) { open = true }
        DropdownMenu(open, { open = false }, shape = RoundedCornerShape(14.dp), containerColor = ink.card) {
            for (time in store.read { it.quickTimes() }.orEmpty()) {
                MenuRow(time.label, null) {
                    open = false
                    choose(time.rule)
                }
            }
            MenuRow("Pick a time…", Glyphs.clock) {
                open = false
                pick()
            }
        }
    }
}

/** ＋ Add: files from the phone become artefacts. */
@Composable
fun AddFilesButton(channel: String?) {
    val store = LocalStore.current
    var open by remember { mutableStateOf(false) }
    fun pick(photos: Boolean) {
        open = false
        store.sys.pick(photos) { picked -> store.take(picked, emptyList()) { files -> store.tell { it.addFiles(channel, files) } } }
    }
    Box {
        RoundButton(Glyphs.plus, "Add files", "artefacts.add", ink.accent) { open = true }
        DropdownMenu(open, { open = false }, shape = RoundedCornerShape(14.dp), containerColor = ink.card) {
            MenuRow("Photos", Glyphs.picture) { pick(true) }
            MenuRow("Files", Glyphs.attach) { pick(false) }
        }
    }
}

/**
 * Reads what was picked, after its sizes are known to fit. When one doesn't fit or can't be read,
 * none is taken and a notice says why.
 */
private fun Store.take(picked: List<Pick>, after: List<FileToSend>, done: (List<FileToSend>) -> Unit) {
    if (picked.isEmpty()) return
    later {
        val had = after.map { it.bytes.size.toULong() }
        checkFiles(had + picked.map { it.size.coerceAtLeast(0).toULong() })?.let { return@later say(it) }
        val read = withContext(Dispatchers.IO) { picked.map { pick -> pick.read()?.let { FileToSend(pick.name, it) } } }
        val lost = picked.zip(read).firstOrNull { it.second == null }
        if (lost != null) return@later say("${lost.first.name} can't be read.")
        val files = read.filterNotNull()
        // A photo changes its size on the way.
        checkFiles(had + files.map { it.bytes.size.toULong() })?.let { return@later say(it) }
        done(files)
    }
}

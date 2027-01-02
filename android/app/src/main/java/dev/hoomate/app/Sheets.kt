package dev.hoomate.app

import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.slideInVertically
import androidx.compose.animation.slideOutVertically
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectVerticalDragGestures
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.DatePicker
import androidx.compose.material3.DatePickerDialog
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.SelectableDates
import androidx.compose.material3.TimePicker
import androidx.compose.material3.rememberDatePickerState
import androidx.compose.material3.rememberTimePickerState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import dev.hoomate.core.AskGo
import dev.hoomate.core.AskIcon
import dev.hoomate.core.AskRow
import dev.hoomate.core.FileKind
import dev.hoomate.core.MenuNode
import dev.hoomate.core.PlaceChoice
import dev.hoomate.core.Rule
import dev.hoomate.core.ScheduleForm
import dev.hoomate.core.WhoDecides
import dev.hoomate.core.cleanEmoji
import dev.hoomate.core.emojiGrid
import dev.hoomate.core.offlineLine
import java.time.Instant
import java.time.LocalDate
import java.time.LocalTime
import java.time.ZoneOffset
import java.time.format.DateTimeFormatter
import java.time.format.FormatStyle

// What comes up over the pages: ask or find, Now, and the forms.

/** The sheet that is open, over a dimmed page. Back, a tap beside it or a pull down closes it. */
@Composable
fun Sheets() {
    val nav = LocalNav.current
    // The last one stays drawn while it slides away.
    var shown by remember { mutableStateOf<Sheet?>(null) }
    LaunchedEffect(nav.sheet) { if (nav.sheet != null) shown = nav.sheet }
    val open = nav.sheet != null
    AnimatedVisibility(open, enter = fadeIn(tween(160)), exit = fadeOut(tween(160))) {
        Box(
            Modifier.fillMaxSize().background(Color.Black.copy(alpha = 0.34f)).clickable(
                remember { MutableInteractionSource() }, null, onClickLabel = "Close",
            ) { nav.sheet = null },
        )
    }
    AnimatedVisibility(
        open, enter = slideInVertically(tween(240)) { it }, exit = slideOutVertically(tween(200)) { it },
    ) {
        BoxWithConstraints(Modifier.fillMaxSize().statusBarsPadding(), Alignment.BottomCenter) {
            val sheet = nav.sheet ?: shown ?: return@BoxWithConstraints
            val shape = RoundedCornerShape(topStart = 22.dp, topEnd = 22.dp)
            Column(
                Modifier.widthIn(max = 720.dp).fillMaxWidth().heightIn(max = maxHeight - 12.dp).clip(shape).background(ink.bg)
                    // A tap in the sheet is not a tap beside it.
                    .pointerInput(Unit) {}
                    .imePadding().navigationBarsPadding(),
            ) {
                Handle { nav.sheet = null }
                when (sheet) {
                    Sheet.Ask -> AskSheet()
                    Sheet.Now -> NowSheet()
                    is Sheet.Schedule -> ScheduleSheet(sheet.form, sheet.fromBox)
                    is Sheet.Name -> NameSheet(sheet.node)
                    is Sheet.Emoji -> EmojiSheet(sheet.node)
                    is Sheet.Move -> MoveSheet(sheet.node)
                    is Sheet.HandOver -> HandOverSheet(sheet.chat, sheet.message)
                    Sheet.NewGroup -> NewSheet(channel = false, group = null, chat = null)
                    is Sheet.NewChannel -> NewSheet(channel = true, group = sheet.group, chat = sheet.chat)
                }
            }
        }
    }
}

@Composable
private fun Handle(close: () -> Unit) {
    Box(
        Modifier.fillMaxWidth().heightIn(min = 26.dp).pointerInput(Unit) {
            var pulled = 0f
            detectVerticalDragGestures(onDragStart = { pulled = 0f }) { _, by ->
                pulled += by
                if (pulled > 60.dp.toPx()) close()
            }
        },
        Alignment.Center,
    ) { Box(Modifier.size(36.dp, 4.dp).clip(CircleShape).background(ink.border)) }
}

// ---- ask or find ----

/** The one box: it finds what is there, asks a channel or a chat, and schedules. */
@Composable
private fun AskSheet() {
    val store = LocalStore.current
    val nav = LocalNav.current
    var words by remember { mutableStateOf("") }
    // The channel chosen with Change channel.
    var picked by remember { mutableStateOf<String?>(null) }
    val focus = remember { FocusRequester() }
    // The channel or chat that is open under it.
    val from = remember {
        nav.path.asReversed().firstNotNullOfOrNull { page ->
            when (page) {
                is Page.Channel -> page.id
                is Page.Files -> page.channel
                is Page.Context -> page.channel
                is Page.Task -> store.task(page.id)?.channelId
                is Page.Artefact -> store.artefact(page.id)?.channelId
                else -> null
            }
        }
    }
    val rows = store.live(words, picked) { it.askRows(words, from, picked) }.orEmpty()

    fun send(channel: String?, rule: Rule?) {
        if (store.offline) return store.say(offlineLine())
        val text = words.trim()
        if (channel == null) {
            store.startChat(text)?.let { nav.open(Page.Channel(it)) }
            return
        }
        val done = if (rule != null) {
            val rest = store.read { it.timeIn(text) }?.rest.orEmpty().ifEmpty { text }
            store.tell { it.schedule(null, channel, rest, rule, true) }
        } else {
            store.run { it.write(channel, text, null, WhoDecides.AUTO, emptyList()) }
        }
        if (done) nav.open(Page.Channel(channel))
    }

    fun run(row: AskRow) = when (val go = row.go) {
        is AskGo.Fill -> words = go.v1
        is AskGo.Send -> send(go.channelId, go.rule)
        else -> nav.follow(go)
    }

    LaunchedEffect(Unit) { focus.requestFocus() }
    Column(Modifier.fillMaxSize().tag("ask.sheet")) {
        Row(
            Modifier.padding(horizontal = 16.dp).fillMaxWidth().heightIn(min = 48.dp).card(radius = 24.dp).padding(start = 14.dp),
            Arrangement.spacedBy(9.dp), Alignment.CenterVertically,
        ) {
            Glyph(Glyphs.find)
            WordsField(
                words, "Ask, find or schedule", Modifier.weight(1f).focusRequester(focus).padding(vertical = 12.dp).tag("ask.field"),
                done = ImeAction.Go, onDone = { rows.firstOrNull()?.let(::run) },
            ) { words = it }
            if (words.isNotEmpty()) RoundButton(Glyphs.close, "Clear", "ask.clear", ink.faint, 44.dp, 17.dp) { words = "" }
        }
        Column(Modifier.weight(1f).verticalScroll(rememberScrollState()).padding(horizontal = 16.dp, vertical = 10.dp)) {
            rows.forEachIndexed { index, row ->
                if (row.head.isNotEmpty()) {
                    Words(row.head, Type.sub, ink.muted, FontWeight.SemiBold, modifier = Modifier.padding(top = if (index == 0) 0.dp else 14.dp, bottom = 2.dp))
                }
                AskLine(row, "ask.row.$index") { run(row) }
                (row.go as? AskGo.Send)?.let { Targets(it.channelId, it.rule) { to -> picked = to } }
            }
        }
    }
}

/** Where the words can go instead: another channel, or no channel at all. */
@Composable
private fun Targets(channel: String?, rule: Rule?, pick: (String) -> Unit) {
    val store = LocalStore.current
    var open by remember { mutableStateOf(false) }
    Box(Modifier.padding(start = 54.dp)) {
        WordButton("Change", "ask.change") { open = true }
        DropdownMenu(open, { open = false }, shape = RoundedCornerShape(14.dp), containerColor = ink.card) {
            fun chose(id: String) {
                open = false
                pick(id)
            }
            if (rule == null) MenuRow("💬 New chat", if (channel == null) Glyphs.check else null) { chose("") }
            for (place in store.read { it.workChannels() }.orEmpty()) {
                MenuRow(place.label, if (place.id == channel) Glyphs.check else null) { chose(place.id) }
            }
        }
    }
}

/** A row of Ask or find, and of Recent. */
@Composable
private fun AskLine(row: AskRow, id: String, tap: () -> Unit) {
    Press(id, Modifier.fillMaxWidth().heightIn(min = 52.dp), onClick = tap) {
        Box(Modifier.size(46.dp, 40.dp), Alignment.Center) {
            when (val icon = row.icon) {
                AskIcon.Find -> Glyph(Glyphs.find)
                AskIcon.Send -> Glyph(Glyphs.send, ink.accent, 24.dp)
                AskIcon.Clock -> Glyph(Glyphs.clock, ink.accent)
                AskIcon.Chat -> Glyph(Glyphs.chat, ink.accent)
                AskIcon.Gear -> Glyph(Glyphs.gear)
                is AskIcon.Place -> Glyph(icon.v1.icon)
                is AskIcon.Emoji -> Words(icon.v1, Type.title)
                is AskIcon.Mark -> Mark(icon.v1)
                is AskIcon.Tag -> KindTag(icon.v1, kindOf(icon.v1))
            }
        }
        Names(row.title, row.detail, lines = 2)
    }
}

private fun kindOf(tag: String): FileKind = when (tag) {
    "MD", "TXT", "PDF", "DOC" -> FileKind.DOCUMENT
    "HTML" -> FileKind.PAGE
    "CSV", "TSV", "XLS" -> FileKind.TABLE
    "IMG", "PNG", "JPG", "GIF", "SVG", "WEBP" -> FileKind.PICTURE
    "VID" -> FileKind.VIDEO
    else -> FileKind.OTHER
}

// ---- Now ----

/** A glance: which agents work, what waits, what runs next, and what was open last. */
@Composable
private fun ColumnScope.NowSheet() {
    val store = LocalStore.current
    val nav = LocalNav.current
    val now = store.live { it.nowPage() } ?: return
    Column(
        Modifier.weight(1f, fill = false).verticalScroll(rememberScrollState()).padding(horizontal = 16.dp).padding(bottom = 16.dp).tag("now.sheet"),
        Arrangement.spacedBy(8.dp),
    ) {
        Row(Modifier.padding(bottom = 4.dp), Arrangement.spacedBy(10.dp), Alignment.CenterVertically) {
            Words("Now", Type.title, modifier = Modifier.semantics { heading() })
            Words(now.line, Type.sub, ink.muted)
        }
        if (now.waits > 0u) {
            Box(Modifier.card(ink.waits)) {
                Press("now.waits", Modifier.row(), onClick = { nav.go(dev.hoomate.core.PlaceId.HOME) }) {
                    AmberCount(now.waits.toInt())
                    Names(if (now.waits == 1u) "Waits for you" else "Wait for you", now.waitsFor)
                    Chevron()
                }
            }
        }
        if (now.working.isNotEmpty()) CardList(now.working) { WorkLine(it) }
        if (now.moreWorking > 0u) QuietLine("${now.moreWorking} more")
        now.next?.let { Box(Modifier.card()) { NextLine(it) } }
        if (now.recent.isNotEmpty()) {
            PartHead("Recent")
            Column { now.recent.forEachIndexed { i, row -> AskLine(row, "now.recent.$i") { nav.follow(row.go) } } }
        }
    }
}

// ---- forms ----

/** A form: Cancel, its name, and the button that does it. */
@Composable
private fun ColumnScope.Form(
    title: String, action: String? = null, ready: Boolean = true, run: () -> Unit = {}, content: @Composable ColumnScope.() -> Unit,
) {
    val nav = LocalNav.current
    Row(Modifier.fillMaxWidth().padding(horizontal = 14.dp).tag("form"), verticalAlignment = Alignment.CenterVertically) {
        Box(Modifier.weight(1f)) { WordButton("Cancel", "form.cancel", color = ink.muted) { nav.sheet = null } }
        Words(title, Type.head, align = TextAlign.Center, lines = 1, modifier = Modifier.semantics { heading() })
        Box(Modifier.weight(1f), Alignment.CenterEnd) {
            if (action != null) WordButton(action, "form.save", enabled = ready, onClick = run)
        }
    }
    Column(
        Modifier.weight(1f, fill = false).verticalScroll(rememberScrollState()).padding(horizontal = 18.dp, vertical = 14.dp),
        Arrangement.spacedBy(16.dp), content = content,
    )
}

/** A field with its name over it. */
@Composable
private fun Field(name: String, content: @Composable () -> Unit) {
    Column(Modifier.fillMaxWidth(), Arrangement.spacedBy(6.dp)) {
        Words(name, Type.sub, ink.muted, FontWeight.Medium)
        content()
    }
}

@Composable
private fun TypedField(
    text: String, hint: String, id: String, modifier: Modifier = Modifier, lines: Int = 1, least: Dp = 48.dp,
    done: () -> Unit = {}, change: (String) -> Unit,
) {
    Box(Modifier.fillMaxWidth().heightIn(min = least).card(radius = 12.dp).padding(horizontal = 14.dp, vertical = 12.dp)) {
        WordsField(
            text, hint, modifier.fillMaxWidth().tag(id), lines,
            done = if (lines == 1) ImeAction.Done else ImeAction.Default, onDone = done, change = change,
        )
    }
}

/** A name on the left and what is picked on the right, which a tap changes. */
@Composable
fun PickRow(name: String, value: String, id: String, modifier: Modifier = Modifier, help: String = "", tap: () -> Unit) {
    Press(id, modifier.fillMaxWidth().heightIn(min = 54.dp).padding(vertical = 8.dp), onClick = tap) {
        Column(Modifier.weight(1f)) {
            Words(name)
            if (help.isNotEmpty()) Words(help, Type.note, ink.muted)
        }
        Words(value, color = ink.accent, lines = 1, modifier = Modifier.widthIn(max = 190.dp))
        Glyph(Glyphs.down, ink.accent, 14.dp)
    }
}

/** A [PickRow] whose choices come down as a menu. */
@Composable
fun <T> MenuPick(
    name: String, on: T, choices: List<Pair<T, String>>, id: String, modifier: Modifier = Modifier, help: String = "", pick: (T) -> Unit,
) {
    var open by remember { mutableStateOf(false) }
    Box {
        PickRow(name, choices.firstOrNull { it.first == on }?.second.orEmpty(), id, modifier, help) { open = true }
        // The menu opens at the right, where the value is.
        Box(Modifier.align(Alignment.BottomEnd)) {
            DropdownMenu(open, { open = false }, shape = RoundedCornerShape(14.dp), containerColor = ink.card) {
                for ((value, label) in choices) {
                    MenuRow(label, if (value == on) Glyphs.check else null, id = "pick.$label") {
                        open = false
                        pick(value)
                    }
                }
            }
        }
    }
}

private val HOW = listOf("Once", "Every day", "Weekdays", "Weekly")
private val DAYS = listOf("Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday")

@Composable
private fun ColumnScope.ScheduleSheet(start: ScheduleForm, box: String?) {
    val store = LocalStore.current
    val nav = LocalNav.current
    var form by remember(start) { mutableStateOf(start) }
    val id = form.scheduleId
    Form(
        if (id == null) "New schedule" else "Schedule", if (id == null) "Schedule" else "Save", form.text.isNotBlank(),
        run = {
            if (store.tell { it.saveSchedule(form, box != null) }) {
                // The words came from a channel's box.
                if (box != null) store.drafts.remove(box)
                nav.sheet = null
            }
        },
    ) {
        Field("What should run") {
            TypedField(form.text, "e.g. Make a morning tech digest as a page", "schedule.text", lines = 6, least = 74.dp) { form = form.copy(text = it) }
        }
        Row(Modifier.fillMaxWidth().card(radius = 12.dp).padding(3.dp)) {
            HOW.forEachIndexed { i, name ->
                val on = form.how.toInt() == i
                Box(
                    Modifier.weight(1f).heightIn(min = 42.dp).clip(RoundedCornerShape(10.dp)).background(if (on) ink.selection else Color.Transparent)
                        .clickable(role = Role.RadioButton) { form = form.copy(how = i.toUInt()) }.semantics { selected = on }.tag("schedule.how.$name"),
                    Alignment.Center,
                ) { Words(name, Type.note, if (on) ink.accent else ink.muted, FontWeight.SemiBold, lines = 1) }
            }
        }
        Column(Modifier.fillMaxWidth().card(radius = 12.dp).padding(horizontal = 14.dp)) {
            if (form.how == 0u) {
                DayRow(form.date) { form = form.copy(date = it) }
                Hairline()
            }
            if (form.how == 3u) {
                MenuPick("Day", form.day.toInt(), DAYS.mapIndexed { i, d -> i to d }, "schedule.day") { form = form.copy(day = it.toUInt()) }
                Hairline()
            }
            TimeRow("Time", form.minute.toInt(), "schedule.time") { form = form.copy(minute = it.toUInt()) }
            Hairline()
            MenuPick("Channel", form.channelId, store.read { it.workChannels() }.orEmpty().map { it.id to it.label }, "schedule.channel") {
                form = form.copy(channelId = it)
            }
        }
        if (id != null) {
            Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                WideButton("Run now", Modifier.weight(1f), id = "schedule.run") { if (store.tell { it.runSchedule(id) }) nav.sheet = null }
                WideButton("Remove", Modifier.weight(1f), Look.Danger, "schedule.remove") { if (store.tell { it.deleteSchedule(id) }) nav.sheet = null }
            }
        }
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun DayRow(date: String, pick: (String) -> Unit) {
    var open by remember { mutableStateOf(false) }
    val day = runCatching { LocalDate.parse(date) }.getOrElse { LocalDate.now() }
    PickRow("Day", day.format(DateTimeFormatter.ofLocalizedDate(FormatStyle.MEDIUM)), "schedule.date") { open = true }
    if (!open) return
    // The picker counts in UTC days.
    val state = rememberDatePickerState(
        day.atStartOfDay(ZoneOffset.UTC).toInstant().toEpochMilli(),
        selectableDates = object : SelectableDates {
            override fun isSelectableDate(utcTimeMillis: Long) =
                !Instant.ofEpochMilli(utcTimeMillis).atZone(ZoneOffset.UTC).toLocalDate().isBefore(LocalDate.now())
        },
    )
    DatePickerDialog({ open = false }, {
        WordButton("OK", "date.ok", Modifier.padding(end = 12.dp, bottom = 8.dp)) {
            state.selectedDateMillis?.let { pick(Instant.ofEpochMilli(it).atZone(ZoneOffset.UTC).toLocalDate().toString()) }
            open = false
        }
    }, dismissButton = { WordButton("Cancel", "date.cancel", color = ink.muted) { open = false } }) { DatePicker(state, showModeToggle = false) }
}

/** A time of the day, as the minute it is. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun TimeRow(name: String, minute: Int, id: String, modifier: Modifier = Modifier, pick: (Int) -> Unit) {
    var open by remember { mutableStateOf(false) }
    val time = LocalTime.of(minute / 60 % 24, minute % 60)
    PickRow(name, time.format(DateTimeFormatter.ofLocalizedTime(FormatStyle.SHORT)), id, modifier) { open = true }
    if (!open) return
    val state = rememberTimePickerState(time.hour, time.minute)
    AlertDialog(
        { open = false },
        {
            WordButton("OK", "time.ok") {
                pick(state.hour * 60 + state.minute)
                open = false
            }
        },
        dismissButton = { WordButton("Cancel", "time.cancel", color = ink.muted) { open = false } },
        containerColor = ink.card, text = { TimePicker(state) },
    )
}

@Composable
private fun ColumnScope.NameSheet(node: MenuNode) {
    val store = LocalStore.current
    val nav = LocalNav.current
    var name by remember { mutableStateOf(store.name(node)) }
    val focus = remember { FocusRequester() }
    fun save() {
        if (store.tell { it.rename(node, name) }) nav.sheet = null
    }
    Form("Rename", "Save", name.isNotBlank(), ::save) {
        TypedField(name, "Name", "name.field", Modifier.focusRequester(focus), done = ::save) { name = it }
        when (node) {
            is MenuNode.Task -> QuietLine("The agent keeps your name for it.")
            is MenuNode.Artefact -> QuietLine("Links to it follow.")
            else -> {}
        }
    }
    LaunchedEffect(Unit) { focus.requestFocus() }
}

/** The emoji to pick from, and a box for any other one. */
@Composable
private fun EmojiPick(on: String, pick: (String) -> Unit) {
    var typed by remember { mutableStateOf("") }
    val all = remember { emojiGrid() }
    Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
        for (line in all.chunked(7)) {
            Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                for (emoji in line) {
                    val here = emoji == on
                    val shape = RoundedCornerShape(11.dp)
                    Box(
                        Modifier.weight(1f).heightIn(min = 46.dp).clip(shape).background(if (here) ink.selection else ink.card)
                            .border(1.dp, if (here) ink.accent else ink.border, shape).clickable(role = Role.Button) { pick(emoji) }
                            .semantics { selected = here }.tag("emoji.$emoji"),
                        Alignment.Center,
                    ) { Words(emoji, Type.title) }
                }
                repeat(7 - line.size) { Box(Modifier.weight(1f)) }
            }
        }
    }
    TypedField(typed, "Or type one", "emoji.other") {
        typed = it
        cleanEmoji(it)?.let(pick)
    }
}

@Composable
private fun ColumnScope.EmojiSheet(node: MenuNode) {
    val store = LocalStore.current
    val nav = LocalNav.current
    val now = when (node) {
        is MenuNode.Group -> store.read { it.groups() }?.firstOrNull { it.id == node.v1 }?.emoji
        is MenuNode.Channel -> store.channel(node.v1)?.emoji
        else -> null
    }
    Form("Emoji") { EmojiPick(now.orEmpty()) { emoji -> if (store.tell { it.setEmoji(node, emoji) }) nav.sheet = null } }
}

/** A list of places; a tap picks one. */
@Composable
private fun ColumnScope.PickSheet(title: String, places: List<PlaceChoice>, pick: (String) -> Unit) {
    Form(title) {
        CardList(places) { place ->
            Press("pick.${place.label}", Modifier.row(), onClick = { pick(place.id) }) {
                Words(place.label, lines = 1, modifier = Modifier.weight(1f))
                if (place.here) Glyph(Glyphs.check, ink.accent, name = "Here now")
            }
        }
    }
}

@Composable
private fun ColumnScope.MoveSheet(node: MenuNode) {
    val store = LocalStore.current
    val nav = LocalNav.current
    PickSheet("Move to", store.read { it.moveTargets(node) }.orEmpty()) { to -> if (store.tell { it.moveTo(node, to) }) nav.sheet = null }
}

/** Which channel does what a chat can't. */
@Composable
private fun ColumnScope.HandOverSheet(chat: String, message: String) {
    val store = LocalStore.current
    val nav = LocalNav.current
    PickSheet("Do it in", store.read { it.workChannels() }.orEmpty()) { channel ->
        if (store.tell { it.takeOffer(chat, message, channel) }) nav.open(Page.Channel(channel))
    }
}

/** A new channel or group; or a chat that becomes a channel. */
@Composable
private fun ColumnScope.NewSheet(channel: Boolean, group: String?, chat: String?) {
    val store = LocalStore.current
    val nav = LocalNav.current
    val groups = store.live { it.groupEdits().filter { g -> !g.archived } }.orEmpty()
    var name by remember { mutableStateOf(chat?.let { store.name(MenuNode.Channel(it)) }.orEmpty()) }
    var emoji by remember { mutableStateOf(if (channel) "📁" else "🗂️") }
    var about by remember { mutableStateOf("") }
    var into by remember { mutableStateOf(group ?: groups.firstOrNull()?.id.orEmpty()) }
    val focus = remember { FocusRequester() }
    Form(
        if (chat != null) "Make it a channel" else if (channel) "New channel" else "New group", if (chat != null) "Make" else "Create",
        name.isNotBlank() && (chat == null || into.isNotEmpty()),
        run = {
            if (store.offline) store.say(offlineLine())
            else if (store.run {
                    when {
                        chat != null -> it.makeChannel(chat, into, name, emoji, about)
                        channel -> it.addChannel(into, name, emoji, about)
                        else -> it.addGroup(name, emoji)
                    }
                }
            ) nav.sheet = null
        },
    ) {
        if (chat != null) QuietLine("Everything in this chat comes along.")
        Field("Name") { TypedField(name, if (channel) "e.g. Garden" else "e.g. Side projects", "new.name", Modifier.focusRequester(focus)) { name = it } }
        if (channel) {
            Field("What it is for (optional)") { TypedField(about, "e.g. Beds, seeds and watering", "new.about", lines = 3) { about = it } }
            // Without a group yet, the core brings one.
            if (groups.isNotEmpty()) Box(Modifier.card(radius = 12.dp).padding(horizontal = 14.dp)) {
                MenuPick("Group", into, groups.map { it.id to "${it.emoji} ${it.name}".trim() }, "new.into") { into = it }
            }
        }
        Field("Emoji") { Column(verticalArrangement = Arrangement.spacedBy(8.dp)) { EmojiPick(emoji) { emoji = it } } }
    }
    if (chat == null) LaunchedEffect(Unit) { focus.requestFocus() }
}

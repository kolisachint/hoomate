package dev.hoomate.app

import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.defaultMinSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicText
import androidx.compose.foundation.text.TextAutoSize
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.MenuDefaults
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.LinkAnnotation
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.TextLinkStyles
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.text.withLink
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.hoomate.core.Alive
import dev.hoomate.core.ArtefactRow
import dev.hoomate.core.Decision
import dev.hoomate.core.FeedKind
import dev.hoomate.core.FileKind
import dev.hoomate.core.MenuAction
import dev.hoomate.core.MenuNode
import dev.hoomate.core.PlaceId
import dev.hoomate.core.RichKind
import dev.hoomate.core.RichSpan
import dev.hoomate.core.ScheduleRow
import dev.hoomate.core.StateMark
import dev.hoomate.core.StepProgress
import dev.hoomate.core.Turn
import dev.hoomate.core.WorkRow
import dev.hoomate.core.markEmoji
import dev.hoomate.core.placeName
import dev.hoomate.core.richLines

// The small pieces the pages share.

val LocalStore = compositionLocalOf<Store> { error("no store") }
val LocalNav = compositionLocalOf<Nav> { error("no nav") }

/** The channel whose words are on the page: a link to a file in them opens from its folder. */
val LocalChannel = compositionLocalOf { "" }

val PlaceId.word: String get() = placeName(this)

/** The name the walk on the emulator finds a thing by. */
fun Modifier.tag(name: String) = testTag(name)

// ---- marks ----

/** How many things wait on the person. */
@Composable
fun AmberCount(count: Int, modifier: Modifier = Modifier) {
    Box(
        modifier.defaultMinSize(22.dp, 22.dp).clip(CircleShape).background(ink.amberSoft).padding(horizontal = 7.dp, vertical = 2.dp)
            .semantics { contentDescription = if (count == 1) "1 needs you" else "$count need you" },
        Alignment.Center,
    ) { Words("$count", Type.note, ink.amber, FontWeight.SemiBold) }
}

/** New, not seen yet. */
@Composable
fun NewDot() {
    Box(Modifier.size(8.dp).clip(CircleShape).background(ink.accent).semantics { contentDescription = "New" })
}

/** A ring that fills with the steps done. */
@Composable
fun ProgressRing(part: Float, color: Color = ink.accent, size: Dp = 21.dp, line: Dp = 2.6.dp) {
    val back = ink.border
    Canvas(Modifier.size(size)) {
        val stroke = Stroke(line.toPx(), cap = StrokeCap.Round)
        val inset = line.toPx() / 2
        val round = this.size.copy(this.size.width - 2 * inset, this.size.height - 2 * inset)
        val at = androidx.compose.ui.geometry.Offset(inset, inset)
        drawArc(back, 0f, 360f, false, at, round, style = stroke)
        drawArc(color, -90f, 360f * part.coerceIn(0.04f, 1f), false, at, round, style = stroke)
    }
}

val StepProgress.part: Float get() = if (total == 0u) 0f else done.toFloat() / total.toFloat()

/** "2/3"; empty without steps. */
val StepProgress.short: String get() = if (total == 0u) "" else "$done/$total"

/** A state: its emoji, or a dot (Settings, Appearance). */
@Composable
fun Mark(mark: StateMark) {
    if (LocalStore.current.useEmoji) {
        Words(markEmoji(mark), Type.note, modifier = Modifier.alpha(if (mark == StateMark.FINISHED) 0.5f else 1f).clearAndSetSemantics { })
    } else {
        Box(Modifier.size(9.dp).clip(CircleShape).background(ink.of(mark)))
    }
}

/** An artefact's kind in a few letters: MD, HTML, CSV. */
@Composable
fun KindTag(tag: String, kind: FileKind, modifier: Modifier = Modifier) {
    val color = ink.of(kind)
    Box(
        modifier.size(46.dp, 24.dp).clip(RoundedCornerShape(6.dp)).background(color.copy(alpha = 0.12f)).clearAndSetSemantics { },
        Alignment.Center,
    ) {
        // The tag has a size of its own: larger words would not fit its box.
        val size = with(androidx.compose.ui.platform.LocalDensity.current) { 11.dp.toSp() }
        Text(tag, color = color, fontSize = size, fontFamily = FontFamily.Monospace, fontWeight = FontWeight.Bold, maxLines = 1)
    }
}

// ---- lists and headings ----

/** The big name at the top of a page, with what is beside it. */
@Composable
fun PageHead(
    title: String,
    emoji: String = "",
    line: String = "",
    small: Boolean = false,
    beside: @Composable RowScope.() -> Unit = {},
) {
    Row(
        Modifier.fillMaxWidth().padding(top = 12.dp, bottom = 6.dp),
        Arrangement.spacedBy(10.dp), Alignment.CenterVertically,
    ) {
        Column(Modifier.weight(1f), Arrangement.spacedBy(3.dp)) {
            Words(
                if (emoji.isEmpty()) title else "$emoji $title", if (small) Type.title else Type.large,
                modifier = Modifier.semantics { heading() }.tag("page.title"),
            )
            if (line.isNotEmpty()) Words(line, Type.sub, ink.muted, modifier = Modifier.tag("page.line"))
        }
        beside()
    }
}

/** A round button with an icon. */
@Composable
fun RoundButton(
    icon: ImageVector, name: String, id: String, color: Color = ink.text, size: Dp = 46.dp, glyph: Dp = 22.dp,
    enabled: Boolean = true, onClick: () -> Unit,
) {
    Box(
        Modifier.size(size).clip(CircleShape).clickable(enabled, name, Role.Button, onClick = onClick).tag(id),
        Alignment.Center,
    ) { Glyph(icon, color, glyph, name = name) }
}

/** A part of a page: its heading, and what is beside it. */
@Composable
fun PartHead(title: String, count: Int? = null, beside: @Composable RowScope.() -> Unit = {}) {
    Row(
        Modifier.fillMaxWidth().padding(top = 18.dp).heightIn(min = 34.dp),
        Arrangement.spacedBy(6.dp), Alignment.CenterVertically,
    ) {
        Words(title, Type.sub, ink.muted, FontWeight.SemiBold, modifier = Modifier.semantics { heading() })
        if (count != null) Words("$count", Type.sub, ink.faint)
        Spacer(Modifier.weight(1f))
        beside()
    }
}

/** The card behind a list or a block. */
@Composable
fun Modifier.card(edge: Color = ink.border, radius: Dp = 16.dp): Modifier {
    val shape = RoundedCornerShape(radius)
    return clip(shape).background(ink.card).border(1.dp, edge, shape)
}

/** Over the page: the card's colour, an edge and a soft shadow. */
@Composable
fun Modifier.floating(shape: Shape): Modifier =
    shadow(6.dp, shape, ambientColor = Color.Black.copy(alpha = 0.25f), spotColor = Color.Black.copy(alpha = 0.25f))
        .background(ink.card, shape).border(1.dp, ink.border, shape).clip(shape)

/** The room a row in a card has. */
fun Modifier.row(): Modifier = fillMaxWidth().heightIn(min = 54.dp).padding(horizontal = 14.dp, vertical = 10.dp)

/** Rows in one card with hairlines between them. */
@Composable
fun <T> CardList(items: List<T>, modifier: Modifier = Modifier, row: @Composable (T) -> Unit) {
    Column(modifier.fillMaxWidth().card()) {
        items.forEachIndexed { index, item ->
            if (index > 0) Hairline()
            row(item)
        }
    }
}

@Composable
fun Hairline() = HorizontalDivider(Modifier.padding(start = 14.dp), 1.dp, ink.border)

/** A quiet line in a card, or on an empty page. */
@Composable
fun QuietLine(text: String, modifier: Modifier = Modifier) = Words(text, Type.sub, ink.muted, modifier = modifier.fillMaxWidth())

/** A button in words, in the accent. */
@Composable
fun WordButton(title: String, id: String, modifier: Modifier = Modifier, enabled: Boolean = true, color: Color = ink.accent, onClick: () -> Unit) {
    Box(
        modifier.heightIn(min = 40.dp).clip(RoundedCornerShape(6.dp)).clickable(enabled, role = Role.Button, onClick = onClick)
            .tag(id),
        Alignment.CenterStart,
    ) { Words(title, Type.sub, if (enabled) color else ink.faint, FontWeight.Medium, lines = 1) }
}

enum class Look { Main, Plain, Danger }

/** The wide buttons in cards and forms. */
@Composable
fun WideButton(title: String, modifier: Modifier = Modifier, look: Look = Look.Plain, id: String = "", enabled: Boolean = true, onClick: () -> Unit) {
    val shape = RoundedCornerShape(12.dp)
    val color = when (look) {
        Look.Main -> ink.onAccent
        Look.Danger -> ink.red
        Look.Plain -> ink.text
    }
    Box(
        modifier.heightIn(min = 46.dp).alpha(if (enabled) 1f else 0.45f).clip(shape)
            .background(if (look == Look.Main) ink.accent else ink.card)
            .then(if (look == Look.Main) Modifier else Modifier.border(1.dp, ink.border, shape))
            .clickable(enabled, role = Role.Button, onClick = onClick).padding(horizontal = 14.dp, vertical = 8.dp)
            .then(if (id.isEmpty()) Modifier else Modifier.tag(id)),
        Alignment.Center,
    ) {
        // Two buttons share a line on a narrow phone: the words get smaller before they break.
        BasicText(
            title, style = Type.body.copy(color = color, fontWeight = FontWeight.SemiBold, textAlign = TextAlign.Center), maxLines = 1,
            overflow = TextOverflow.Ellipsis, autoSize = TextAutoSize.StepBased(Type.body.fontSize * 0.75f, Type.body.fontSize, 0.5.sp),
        )
    }
}

@Composable
fun Chevron() = Glyph(Glyphs.right, ink.faint, 14.dp)

/** A name with a quieter line under it. */
@Composable
fun RowScope.Names(name: String, detail: String, modifier: Modifier = Modifier, lines: Int = 1, color: Color = ink.text, fresh: Boolean = false) {
    Column(modifier.weight(1f), Arrangement.spacedBy(1.dp)) {
        Row(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalAlignment = Alignment.CenterVertically) {
            Words(name, Type.body, color, FontWeight.Medium, lines, modifier = Modifier.weight(1f, fill = false))
            if (fresh) NewDot()
        }
        if (detail.isNotEmpty()) Words(detail, Type.note, ink.muted, lines = 1)
    }
}

/** A row of a list: a tap opens it, a long press brings its menu. */
@OptIn(ExperimentalFoundationApi::class)
@Composable
fun Press(
    id: String, modifier: Modifier = Modifier, node: MenuNode? = null, enabled: Boolean = true, onClick: () -> Unit,
    content: @Composable RowScope.() -> Unit,
) {
    var open by remember { mutableStateOf(false) }
    val haptic = LocalHapticFeedback.current
    Box {
        Row(
            Modifier.combinedClickable(
                enabled, role = Role.Button, onLongClickLabel = if (node == null) null else "Options",
                onLongClick = if (node == null) null else {
                    {
                        haptic.performHapticFeedback(HapticFeedbackType.LongPress)
                        open = true
                    }
                },
                onClick = onClick,
            ).then(modifier).tag(id),
            Arrangement.spacedBy(12.dp), Alignment.CenterVertically, content,
        )
        if (node != null) NodeMenu(node, open) { open = false }
    }
}

// ---- rows ----

/** An artefact in a list: its kind, its name and where it is from. */
@Composable
fun ArtefactLine(row: ArtefactRow) {
    val nav = LocalNav.current
    Press("row.artefact.${row.name}", Modifier.row(), MenuNode.Artefact(row.id), onClick = { nav.open(Page.Artefact(row.id)) }) {
        KindTag(row.tag, row.kind)
        Names(row.name, row.detail, fresh = row.fresh)
        Chevron()
    }
}

/** An agent at work: a ring with how far it is, the task, and its channel. */
@Composable
fun WorkLine(row: WorkRow) {
    val nav = LocalNav.current
    Press("work.${row.taskId}", Modifier.row(), MenuNode.Task(row.taskId), onClick = { nav.open(Page.Task(row.taskId)) }) {
        if (row.inLine) Glyph(Glyphs.clock, ink.faint, 21.dp) else ProgressRing(row.progress.part, ink.of(row.live?.alive ?: Alive.WORKING))
        Names(row.title, row.step)
        Words("${row.channelEmoji} ${row.progress.short}".trim(), Type.note, ink.muted)
    }
}

/** A schedule in one line: what runs, and when next. */
@Composable
fun NextLine(row: ScheduleRow) {
    val store = LocalStore.current
    val nav = LocalNav.current
    Press("next.${row.id}", Modifier.row(), onClick = { editSchedule(store, nav, row.id) }) {
        Glyph(Glyphs.clock, ink.faint, 21.dp)
        Names(row.title, "")
        Words(row.next, Type.note, ink.muted, lines = 1)
    }
}

fun editSchedule(store: Store, nav: Nav, id: String) {
    store.read { it.scheduleEdit(id) }?.let { nav.sheet = Sheet.Schedule(it) }
}

/** A decision that was made: the answer, and what it was about. */
@Composable
fun DecisionLine(decision: Decision, withTask: Boolean = false) {
    val nav = LocalNav.current
    Row(Modifier.fillMaxWidth().padding(vertical = 6.dp), Arrangement.spacedBy(9.dp)) {
        Glyph(Glyphs.check, ink.green, 18.dp)
        Column(Modifier.weight(1f), Arrangement.spacedBy(1.dp)) {
            Words(decision.answer, Type.sub, weight = FontWeight.Medium)
            if (decision.question.isNotEmpty()) Words(decision.question, Type.note, ink.muted)
            val task = decision.taskId
            if (withTask && task != null) {
                Words(
                    "${decision.channelEmoji} ${decision.taskTitle}", Type.note, ink.accent, lines = 1,
                    modifier = Modifier.clickable { nav.open(Page.Task(task)) }.padding(vertical = 4.dp),
                )
            }
        }
        Words(decision.age, Type.note, ink.faint)
    }
}

// ---- what waits on the person ----

/**
 * A question with its answers, or a stop with its actions. Everything the person needs to decide
 * is in it; the command or the files stay behind Show details.
 */
@Composable
fun TurnBlock(turn: Turn) {
    val store = LocalStore.current
    var details by rememberSaveable(turn.key) { mutableStateOf(false) }
    Column(verticalArrangement = Arrangement.spacedBy(9.dp)) {
        Words(turn.question, Type.head, modifier = Modifier.tag("turn.question"))
        if (turn.detail.isNotEmpty()) {
            WordButton(if (details) "Hide details" else "Show details", "turn.details") { details = !details }
            if (details) {
                SelectionContainer {
                    Words(
                        turn.detail, Type.code,
                        modifier = Modifier.fillMaxWidth().clip(RoundedCornerShape(10.dp)).background(ink.panel).padding(10.dp),
                    )
                }
            }
        }
        when {
            turn.stopped -> {
                fun act(action: MenuAction) {
                    val id = turn.taskId ?: return
                    store.tell { it.act(MenuNode.Task(id), action) }
                }
                WideButton("Resume", Modifier.fillMaxWidth(), Look.Main, "turn.first") { act(MenuAction.RESUME) }
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    WideButton("Start again", Modifier.weight(1f)) { act(MenuAction.RESTART) }
                    WideButton("Drop it", Modifier.weight(1f), Look.Danger) { act(MenuAction.DROP) }
                }
            }
            turn.approval -> {
                // Approve is as wide as the card; the others share a line.
                turn.choices.firstOrNull()?.let { first ->
                    WideButton(first.label, Modifier.fillMaxWidth(), Look.Main, "turn.first") { store.answer(turn, first) }
                }
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    for (choice in turn.choices.drop(1)) {
                        WideButton(
                            choice.label, Modifier.weight(1f), if (choice.danger) Look.Danger else Look.Plain, "turn.${choice.id}",
                        ) { store.answer(turn, choice) }
                    }
                }
            }
            else -> for (choice in turn.choices) {
                val shape = RoundedCornerShape(12.dp)
                Column(
                    Modifier.fillMaxWidth().heightIn(min = 50.dp).clip(shape).background(ink.bg)
                        .border(1.dp, if (choice.suggested) ink.accent else ink.border, shape)
                        .clickable(role = Role.Button) { store.answer(turn, choice) }
                        .padding(horizontal = 13.dp, vertical = 9.dp).tag("turn.${choice.id}"),
                    Arrangement.Center,
                ) {
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        Words(
                            choice.label, Type.body, if (choice.danger) ink.red else ink.text, FontWeight.SemiBold,
                            modifier = Modifier.weight(1f),
                        )
                        if (choice.suggested) Words("Suggested", Type.small, ink.accent, FontWeight.SemiBold)
                    }
                    if (choice.detail.isNotEmpty()) Words(choice.detail, Type.note, ink.muted)
                }
            }
        }
    }
}

/** The card a turn is in. */
@Composable
fun TurnCard(turn: Turn, head: @Composable ColumnScope.() -> Unit = {}) {
    Column(
        Modifier.fillMaxWidth().card(if (turn.stopped) ink.border else ink.waits).padding(14.dp),
        Arrangement.spacedBy(8.dp),
    ) {
        head()
        TurnBlock(turn)
    }
}

// ---- menus ----

/** A thing's own menu. What each line may do is the core's. */
@Composable
fun NodeMenu(node: MenuNode, open: Boolean, more: @Composable ColumnScope.(close: () -> Unit) -> Unit = {}, close: () -> Unit) {
    val store = LocalStore.current
    val nav = LocalNav.current
    DropdownMenu(
        open, close, shape = RoundedCornerShape(14.dp), containerColor = ink.card, border = BorderStroke(1.dp, ink.border),
    ) {
        for (line in store.menu(node)) {
            if (line.lineAbove) HorizontalDivider(Modifier.padding(vertical = 4.dp), 1.dp, ink.border)
            MenuRow(line.label, line.action.icon, line.enabled, line.danger, "menu.${line.label}") {
                close()
                runMenu(store, nav, node, line.action)
            }
        }
        more(close)
    }
}

@Composable
fun MenuRow(label: String, icon: ImageVector?, enabled: Boolean = true, danger: Boolean = false, id: String = "menu.$label", onClick: () -> Unit) {
    val color = if (!enabled) ink.faint else if (danger) ink.red else ink.text
    DropdownMenuItem(
        { Words(label, Type.body, color) }, onClick, Modifier.tag(id), enabled = enabled,
        leadingIcon = icon?.let { { Glyph(it, if (danger && enabled) ink.red else ink.muted, 20.dp) } },
        contentPadding = MenuDefaults.DropdownMenuItemContentPadding,
    )
}

/** Runs a line of a menu: the ones that open a page or a form here, the rest on the laptop. */
private fun runMenu(store: Store, nav: Nav, node: MenuNode, action: MenuAction) {
    when (action) {
        MenuAction.RENAME -> nav.sheet = Sheet.Name(node)
        MenuAction.CHANGE_EMOJI -> nav.sheet = Sheet.Emoji(node)
        MenuAction.MOVE_TO -> nav.sheet = Sheet.Move(node)
        MenuAction.NEW_CHANNEL -> if (node is MenuNode.Group) nav.sheet = Sheet.NewChannel(group = node.v1)
        MenuAction.MAKE_CHANNEL -> if (node is MenuNode.Channel) nav.sheet = Sheet.NewChannel(chat = node.v1)
        MenuAction.SETTINGS -> if (node is MenuNode.Channel) nav.open(Page.ChannelSettings(node.v1))
        MenuAction.CONTEXT -> if (node is MenuNode.Channel) nav.open(Page.Context(node.v1))
        MenuAction.ARTEFACTS -> if (node is MenuNode.Channel) nav.open(Page.Files(node.v1))
        MenuAction.OPEN_TASK -> if (node is MenuNode.Artefact) store.artefact(node.v1)?.taskId?.let { nav.open(Page.Task(it)) }
        MenuAction.REPEAT -> if (node is MenuNode.Task) repeatTask(store, nav, node.v1)
        MenuAction.COPY_SESSION -> if (node is MenuNode.Task) store.task(node.v1)?.session?.let { copy(store, it) }
        MenuAction.COPY_TEXT -> when (node) {
            is MenuNode.Talk -> store.read { it.answerText(node.channel, node.id) }?.let { copy(store, it) }
            is MenuNode.Artefact -> {
                // The text is here while the artefact is open; elsewhere open it first.
                val text = store.document?.takeIf { it.isFile(store.artefact(node.v1)) }?.state as? OpenedDocument.State.Ready
                if (text != null) copy(store, text.text) else nav.open(Page.Artefact(node.v1))
            }
            else -> {}
        }
        MenuAction.SAVE_COPY -> if (node is MenuNode.Artefact) store.take(node.v1, share = false)
        MenuAction.SHARE -> if (node is MenuNode.Artefact) store.take(node.v1, share = true)
        MenuAction.BRANCH -> if (node is MenuNode.Checkpoint) {
            var chat: String? = null
            store.run { chat = it.branch(node.channel, node.id) }
            chat?.let { nav.open(Page.Channel(it)) }
        }
        MenuAction.ARCHIVE, MenuAction.DELETE, MenuAction.REMOVE_ARTEFACT -> {
            val page = when (node) {
                is MenuNode.Channel -> Page.Channel(node.v1)
                is MenuNode.Artefact -> Page.Artefact(node.v1)
                else -> null
            }
            if (store.tell { it.act(node, action) } && page != null) nav.leave { it == page }
        }
        else -> store.tell { it.act(node, action) }
    }
}

fun copy(store: Store, text: String) {
    store.sys.copy(text)
    store.say("Copied.")
}

private fun repeatTask(store: Store, nav: Nav, id: String) {
    val task = store.task(id) ?: return
    // The person's own words for it, else its title.
    val words = task.messages.firstNotNullOfOrNull { (it.kind as? FeedKind.You)?.text?.ifEmpty { null } } ?: task.title
    store.read { it.scheduleForm(words, task.channelId, null) }?.let { nav.sheet = Sheet.Schedule(it) }
}

/** The ⋯ of a row. */
@Composable
fun MoreButton(node: MenuNode, id: String = "more") {
    var open by remember { mutableStateOf(false) }
    Box {
        RoundButton(Glyphs.more, "Options", id, ink.muted) { open = true }
        NodeMenu(node, open) { open = false }
    }
}

// ---- words ----

/** An agent's words, drawn: paragraphs, lists, headings, code, bold and links. */
@Composable
fun RichText(text: String, style: TextStyle = Type.body, modifier: Modifier = Modifier) {
    val lines = remember(text) { richLines(text) }
    Column(modifier, Arrangement.spacedBy(3.dp)) {
        lines.forEachIndexed { index, line ->
            val at = Modifier.padding(start = (line.depth.toInt() * 16).dp, top = if (line.gap && index > 0) 6.dp else 0.dp)
            when (line.kind) {
                RichKind.TEXT, RichKind.NUMBER -> Spans(line.spans, style, at)
                RichKind.HEADING -> Spans(line.spans, style.copy(fontWeight = FontWeight.Bold), at)
                RichKind.BULLET -> Row(at, Arrangement.spacedBy(7.dp)) {
                    Words("•", style, ink.muted)
                    Spans(line.spans, style, Modifier)
                }
                RichKind.CODE -> Words(
                    line.spans.joinToString("") { it.text }, Type.code,
                    modifier = at.fillMaxWidth().background(ink.panel).padding(horizontal = 8.dp, vertical = 2.dp),
                )
            }
        }
    }
}

@Composable
private fun Spans(spans: List<RichSpan>, style: TextStyle, modifier: Modifier) {
    val store = LocalStore.current
    val nav = LocalNav.current
    val channel = LocalChannel.current
    val ink = ink
    val words: AnnotatedString = remember(spans, ink, channel) {
        buildAnnotatedString {
            for (span in spans) {
                val look = SpanStyle(
                    fontWeight = if (span.bold) FontWeight.Bold else null,
                    fontFamily = if (span.code) FontFamily.Monospace else null,
                    fontSize = if (span.code) 13.5.sp else androidx.compose.ui.unit.TextUnit.Unspecified,
                    background = if (span.code) ink.panel else Color.Unspecified,
                )
                if (span.link.isEmpty()) {
                    withStyle(look) { append(span.text) }
                } else {
                    val link = LinkAnnotation.Clickable(span.link, TextLinkStyles(look.copy(color = ink.accent))) {
                        // A path in the channel's folder opens in the app, the rest goes to the system.
                        if ("://" in span.link || span.link.startsWith("mailto:")) store.sys.open(span.link)
                        else if (channel.isNotEmpty()) nav.openFile(span.link, channel, store)
                    }
                    withLink(link) { append(span.text) }
                }
            }
        }
    }
    Text(words, modifier, style = style, color = ink.text, overflow = TextOverflow.Clip)
}

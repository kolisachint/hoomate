package dev.hoomate.app

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.AlertDialog
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import dev.hoomate.core.HostSettings
import dev.hoomate.core.MenuAction
import dev.hoomate.core.MenuNode
import dev.hoomate.core.PlaceId
import dev.hoomate.core.alwaysAskLabels
import dev.hoomate.core.askChoices
import dev.hoomate.core.connLine
import dev.hoomate.core.filesChoices
import dev.hoomate.core.idleChoices
import dev.hoomate.core.keepChatsLabels
import dev.hoomate.core.missedLabels
import dev.hoomate.core.openToLabels
import dev.hoomate.core.phoneSettingsPages

/** Lines in one card, with a quiet word under them. */
@Composable
private fun Section(head: String = "", note: String = "", content: @Composable ColumnScope.() -> Unit) {
    if (head.isNotEmpty()) PartHead(head) else Box(Modifier.heightIn(min = 6.dp))
    Column(Modifier.fillMaxWidth().card().padding(horizontal = 14.dp), content = content)
    if (note.isNotEmpty()) Words(note, Type.note, ink.muted, modifier = Modifier.padding(horizontal = 4.dp))
}

@Composable
private fun Line() = androidx.compose.material3.HorizontalDivider(Modifier, 1.dp, ink.border)

/** A row that opens a page. */
@Composable
private fun OpenRow(name: String, id: String, emoji: String = "", help: String = "", value: String = "", open: () -> Unit) {
    Press(id, Modifier.fillMaxWidth().heightIn(min = 54.dp).padding(vertical = 8.dp), onClick = open) {
        if (emoji.isNotEmpty()) Words(emoji)
        Names(name, help)
        if (value.isNotEmpty()) Words(value, color = ink.muted, lines = 1)
        Chevron()
    }
}

@Composable
private fun SwitchRow(name: String, on: Boolean, id: String, help: String = "", change: (Boolean) -> Unit) {
    Row(Modifier.fillMaxWidth().heightIn(min = 54.dp).padding(vertical = 6.dp), Arrangement.spacedBy(12.dp), Alignment.CenterVertically) {
        Column(Modifier.weight(1f)) {
            Words(name)
            if (help.isNotEmpty()) Words(help, Type.note, ink.muted)
        }
        Flip(on, name, id, change)
    }
}

/** A name on the left and its value on the right. */
@Composable
private fun InfoRow(name: String, value: String) {
    Row(Modifier.fillMaxWidth().heightIn(min = 48.dp).padding(vertical = 8.dp), Arrangement.spacedBy(16.dp), Alignment.CenterVertically) {
        Words(name)
        Words(value, color = ink.muted, align = TextAlign.End, modifier = Modifier.weight(1f))
    }
}

/** Settings: a list of sections, each a page of its own. */
@Composable
fun SettingsView() {
    val nav = LocalNav.current
    PageScroll(Page.Settings) {
        PageHead("Settings")
        Section {
            phoneSettingsPages().forEachIndexed { i, page ->
                if (i > 0) Line()
                OpenRow(page.name, "settings.${page.id}", page.emoji) { nav.open(Page.Section(page.id)) }
            }
        }
    }
}

/** One settings section's page. */
@Composable
fun SettingsSectionView(id: String) {
    val section = sectionNamed(id)
    PageScroll(Page.Section(id)) {
        PageHead(section?.name ?: "Settings", section?.emoji.orEmpty())
        when (id) {
            "general" -> General()
            "workstation" -> Workstation()
            "permissions" -> Permissions()
            "channels" -> Channels()
            "appearance" -> Appearance()
            "about" -> About()
            else -> HostPage(id)
        }
    }
}

@Composable
private fun General() {
    val store = LocalStore.current
    Section {
        MenuPick("On open, show", store.openTo, openToLabels().mapIndexed { i, l -> i to l }, "settings.opento") { store.openTo = it }
        Line()
        MenuPick(
            "Morning line in Home", store.morningHour, listOf(-1 to "Off", 7 to "From 7", 8 to "From 8", 9 to "From 9"), "settings.morning",
        ) { store.morningHour = it }
    }
}

/** The laptop this phone talks to, and pairing again. */
@Composable
private fun Workstation() {
    val store = LocalStore.current
    val nav = LocalNav.current
    var asking by remember { mutableStateOf(false) }
    Section {
        InfoRow("Laptop", store.read { it.hostName() }.orEmpty().ifEmpty { "Not known yet" })
        for (row in store.live { it.health() }.orEmpty()) {
            Line()
            InfoRow(row.name, row.line)
        }
        if (store.offline) {
            Line()
            InfoRow("Connection", connLine(store.conn))
        }
    }
    Section {
        WordButton("Pair again", "settings.pairagain", Modifier.fillMaxWidth().heightIn(min = 50.dp), color = ink.red) { asking = true }
    }
    if (asking) {
        AlertDialog(
            { asking = false },
            {
                WordButton("Forget it", "pairagain.yes", color = ink.red) {
                    // The next laptop starts at Home, not on a page of this one.
                    nav.go(PlaceId.HOME)
                    store.unpair()
                }
            },
            dismissButton = { WordButton("Cancel", "pairagain.no", color = ink.muted) { asking = false } },
            title = { Words("Forget this laptop?", Type.head) },
            text = { Words("You need a new line from hoomate pair to come back.", color = ink.muted) },
            containerColor = ink.card,
        )
    }
}

/** What the laptop waits for. Only the laptop's own hoomate can allow it. */
@Composable
private fun Permissions() {
    val store = LocalStore.current
    val needs = store.live { it.needs() }.orEmpty()
    if (needs.isEmpty()) {
        QuietLine("Nothing to allow.", Modifier.tag("settings.needs"))
        return
    }
    Section {
        needs.forEachIndexed { i, need ->
            if (i > 0) Line()
            Column(Modifier.fillMaxWidth().padding(vertical = 10.dp).tag("need.${need.id}"), Arrangement.spacedBy(2.dp)) {
                Row {
                    Words(need.name, modifier = Modifier.weight(1f))
                    Words(need.stands, color = if (need.allowed) ink.green else ink.amber)
                }
                Words(need.words, Type.note, ink.muted)
            }
        }
    }
}

@Composable
private fun About() {
    val store = LocalStore.current
    val versions = store.read { it.hostVersions() }
    fun known(v: String?) = v.orEmpty().ifEmpty { "Not known yet" }
    Section {
        InfoRow("This app", store.sys.version)
        Line()
        InfoRow("hoomate on the laptop", known(versions?.host))
        Line()
        InfoRow("hoocode", known(versions?.hoocode))
    }
}

/** Every group with its channels, new groups and channels, and what is archived. */
@Composable
private fun Channels() {
    val store = LocalStore.current
    val nav = LocalNav.current
    val groups = store.live { it.groupEdits() }.orEmpty()
    for (group in store.live { it.groups() }.orEmpty()) {
        if (group.name.isNotEmpty()) PartHead("${group.emoji} ${group.name}".trim()) { MoreButton(MenuNode.Group(group.id)) }
        Column(Modifier.fillMaxWidth().card().padding(horizontal = 14.dp)) {
            group.channels.forEachIndexed { i, channel ->
                if (i > 0) Line()
                OpenRow(channel.name, "settings.channel.${channel.name}", channel.emoji, store.read { it.channelEdit(channel.id) }?.folder.orEmpty()) {
                    nav.open(Page.ChannelSettings(channel.id))
                }
            }
            if (group.channels.isEmpty()) QuietLine("No channels yet", Modifier.padding(vertical = 15.dp))
        }
    }
    val oldGroups = groups.filter { it.archived }
    val oldChannels = store.live { it.archivedChannels() }.orEmpty()
    if (oldGroups.isEmpty() && oldChannels.isEmpty()) return
    Section("Archived") {
        for (group in oldGroups) Restore("${group.emoji} ${group.name}", "Group") { store.save(group.copy(archived = false)) }
        for (channel in oldChannels) {
            val shut = oldGroups.any { it.id == channel.groupId }
            Restore("${channel.emoji} ${channel.name}", if (shut) "Restore its group first" else "", !shut) { store.save(channel.copy(archived = false)) }
        }
    }
}

@Composable
private fun Restore(name: String, note: String, can: Boolean = true, restore: () -> Unit) {
    Row(Modifier.fillMaxWidth().heightIn(min = 52.dp), Arrangement.spacedBy(8.dp), Alignment.CenterVertically) {
        Names(name, note)
        if (can) WordButton("Restore", "settings.restore", onClick = restore)
    }
}

/** Settings kept on this phone only. */
@Composable
private fun Appearance() {
    val store = LocalStore.current
    Section {
        MenuPick("Theme", store.theme, listOf("System", "Light", "Dark").map { it to it }, "settings.theme") { store.theme = it }
        Line()
        SwitchRow("Emoji for states", store.useEmoji, "settings.emoji", "Off: coloured dots.") { store.useEmoji = it }
    }
}

/**
 * Agents, Approvals and Notifications: the laptop's own settings, the same on every device. A
 * switch or a pick saves at once; a box saves with Done.
 */
@Composable
private fun HostPage(id: String) {
    val store = LocalStore.current
    val now = store.live { it.hostSettings() }
    if (now == null || store.read { it.hostVersions() }?.host.isNullOrEmpty()) {
        QuietLine("Waiting for your laptop's settings.")
        return
    }
    fun save(new: HostSettings) {
        store.tellNothing { it.setHostSettings(new) }
    }
    when (id) {
        "agents" -> Agents(now, ::save)
        "approvals" -> Approvals(now, ::save)
        else -> Notifications(now, ::save)
    }
}

@Composable
private fun Agents(s: HostSettings, save: (HostSettings) -> Unit) {
    val store = LocalStore.current
    Section {
        SwitchRow("Start tasks without asking", s.startWithoutAsking, "settings.autostart") { save(s.copy(startWithoutAsking = it)) }
        Line()
        MenuPick("Show", s.postEveryStep, listOf(false to "Final answer", true to "Every step"), "settings.show") { save(s.copy(postEveryStep = it)) }
    }
    Section {
        val models = store.read { it.modelChoices() }.orEmpty().map { it.value.ifEmpty { null } to it.label }
        val extra = s.model?.takeIf { m -> models.none { it.first == m } }?.let { listOf<Pair<String?, String>>(it to store.read { c -> c.modelLabel(it) }.orEmpty()) }
        MenuPick("Model", s.model, models + extra.orEmpty(), "settings.model") { save(s.copy(model = it)) }
        Line()
        MenuPick("Effort", s.effort, listOf<Pair<String?, String>>(null to "Model default") + store.read { it.effortChoices(s.model) }.orEmpty().map { it.value to it.label }, "settings.effort") {
            save(s.copy(effort = it))
        }
    }
    Section {
        MenuPick("Tasks at the same time", s.maxRunning.toInt(), (1..16).map { it to "$it" }, "settings.running", help = "The rest wait in line.") { save(s.copy(maxRunning = it.toUInt())) }
        Line()
        MenuPick("Close idle sessions after", s.idleMinutes, idleChoices().map { it.minutes to it.label }, "settings.idle") { save(s.copy(idleMinutes = it)) }
        Line()
        MenuPick("Archive a chat after", s.keepChats.toInt(), keepChatsLabels().mapIndexed { i, l -> i to l }, "settings.keepchats") { save(s.copy(keepChats = it.toUInt())) }
        Line()
        MenuPick("A schedule missed while asleep", s.missed.toInt(), missedLabels().mapIndexed { i, l -> i to l }, "settings.missed") { save(s.copy(missed = it.toUInt())) }
    }
}

@Composable
private fun Approvals(s: HostSettings, save: (HostSettings) -> Unit) {
    val asks = askChoices()
    Section("Before commands and file changes", asks.firstOrNull { it.choice == s.ask }?.help.orEmpty()) {
        asks.forEachIndexed { i, choice ->
            if (i > 0) Line()
            Press("settings.ask.${choice.label}", Modifier.fillMaxWidth().heightIn(min = 50.dp), onClick = { save(s.copy(ask = choice.choice)) }) {
                Words(choice.label, modifier = Modifier.weight(1f))
                if (choice.choice == s.ask) Glyph(Glyphs.check, ink.accent, name = "Picked")
            }
        }
    }
    Section("Always ask before", "Agents are told to ask. hoocode doesn't enforce it.") {
        alwaysAskLabels().forEachIndexed { i, label ->
            if (i > 0) Line()
            SwitchRow(label, s.alwaysAsk.getOrElse(i) { false }, "settings.always.$i") { on ->
                save(s.copy(alwaysAsk = s.alwaysAsk.mapIndexed { at, was -> if (at == i) on else was }))
            }
        }
    }
    Section(note = "It limits edits, not commands: a command can still reach other folders.") {
        MenuPick("File access", s.files, filesChoices().map { it.choice to it.label }, "settings.files") { save(s.copy(files = it)) }
    }
}

@Composable
private fun Notifications(s: HostSettings, save: (HostSettings) -> Unit) {
    val store = LocalStore.current
    Section("Phone alerts through ntfy", "Only when something needs you. Anyone who knows the topic can read them, so pick a long random one.") {
        TypedRow("Server", s.ntfyServer, "https://ntfy.sh", "settings.ntfyserver") { save(s.copy(ntfyServer = it)) }
        Line()
        TypedRow("Topic", s.ntfyTopic, "none", "settings.ntfytopic") { save(s.copy(ntfyTopic = it)) }
        if (s.ntfyTopic.isNotEmpty()) {
            Line()
            OpenRow("Open ntfy", "settings.ntfyopen", help = "To subscribe this phone to the topic.") {
                // The ntfy app takes this address; without it nothing opens, and a notice says so.
                val server = s.ntfyServer.substringAfter("://").trimEnd('/')
                store.sys.open("ntfy://$server/${s.ntfyTopic}")
            }
        }
    }
    Section(note = "No alerts in these hours.") {
        SwitchRow("Quiet hours", s.quietFrom != null, "settings.quiet") { on ->
            save(s.copy(quietFrom = if (on) "22:00" else null, quietTo = if (on) "07:00" else null))
        }
        val from = s.quietFrom
        val to = s.quietTo
        if (from != null && to != null) {
            Line()
            TimeRow("From", minuteOf(from), "settings.quietfrom") { save(s.copy(quietFrom = clockOf(it))) }
            Line()
            TimeRow("To", minuteOf(to), "settings.quietto") { save(s.copy(quietTo = clockOf(it))) }
        }
    }
}

private fun minuteOf(clock: String): Int = clock.split(":").map { it.toIntOrNull() ?: 0 }.let { it[0] * 60 + it.getOrElse(1) { 0 } }
private fun clockOf(minute: Int): String = "%02d:%02d".format(java.util.Locale.ROOT, minute / 60, minute % 60)

/** A value that is typed, and saved with Done. */
@Composable
private fun TypedRow(name: String, value: String, hint: String, id: String, save: (String) -> Unit) {
    var text by remember(value) { mutableStateOf(value) }
    Row(Modifier.fillMaxWidth().heightIn(min = 54.dp), Arrangement.spacedBy(14.dp), Alignment.CenterVertically) {
        Words(name)
        WordsField(
            text, hint, Modifier.weight(1f).padding(vertical = 14.dp).tag(id), plain = true, done = ImeAction.Done, onDone = { if (text.trim() != value) save(text.trim()) },
        ) { text = it }
        if (text.trim() != value) WordButton("Save", "$id.save") { save(text.trim()) }
    }
}

// ---- a channel's settings ----

/**
 * A channel's or a chat's settings: its name, what it is for, group, folder, instructions, model,
 * and archiving or deleting it.
 */
@Composable
fun ChannelSettingsView(channel: String) {
    val store = LocalStore.current
    val nav = LocalNav.current
    val node = MenuNode.Channel(channel)
    val info = store.channel(channel)
    val edit = store.read { it.channelEdit(channel) }
    PageScroll(Page.ChannelSettings(channel)) {
        PageHead(info?.name ?: "Channel", info?.emoji.orEmpty())
        if (info == null || edit == null || !info.live) {
            QuietLine("Restore it in Settings › Channels.")
            return@PageScroll
        }
        val lines = store.menu(node)
        fun can(action: MenuAction) = lines.any { it.action == action && it.enabled }
        Section {
            OpenRow("Artefacts", "channelsettings.artefacts", value = "${info.artefacts}") { nav.open(Page.Files(channel)) }
            Line()
            OpenRow("Context", "channelsettings.context", help = info.contextLine) { nav.open(Page.Context(channel)) }
            Line()
            OpenRow("Instructions", "channelsettings.instructions", help = "What the agent is told every time") { nav.open(Page.Instructions(channel)) }
        }
        Section {
            if (can(MenuAction.RENAME)) OpenRow("Name", "channelsettings.name", value = info.name) { nav.sheet = Sheet.Name(node) }
            if (can(MenuAction.CHANGE_EMOJI)) {
                Line()
                OpenRow("Emoji", "channelsettings.emoji", value = info.emoji) { nav.sheet = Sheet.Emoji(node) }
            }
            if (can(MenuAction.MOVE_TO)) {
                Line()
                OpenRow("Group", "channelsettings.group", value = info.group) { nav.sheet = Sheet.Move(node) }
            }
            if (!info.chat) {
                Line()
                TypedRow("About", edit.description, "What it is for", "channelsettings.description") { store.save(edit.copy(description = it)) }
                Line()
                Column(Modifier.padding(vertical = 9.dp)) {
                    Words("Folder")
                    Words(edit.folder, Type.code, ink.muted, lines = 2)
                }
            }
        }
        Section {
            val models = store.read { it.modelChoices() }.orEmpty().map { it.value.ifEmpty { null } to it.label }
            MenuPick("Model", edit.model, models, "channelsettings.model") { store.save(edit.copy(model = it)) }
            Line()
            MenuPick("Effort", edit.effort, listOf<Pair<String?, String>>(null to "Host default") + store.read { it.effortChoices(edit.model) }.orEmpty().map { it.value to it.label }, "channelsettings.effort") {
                store.save(edit.copy(effort = it))
            }
            if (info.session.isNotEmpty()) {
                Line()
                Press("channelsettings.copysession", Modifier.fillMaxWidth().heightIn(min = 54.dp), onClick = { copy(store, info.session) }) {
                    Names("Open in hoocode", "Copies the line for a terminal")
                    Glyph(Glyphs.copy, ink.accent)
                }
            }
        }
        Section(note = if (can(MenuAction.ARCHIVE)) "Everything is kept, and you can restore it." else "") {
            if (can(MenuAction.MAKE_CHANNEL)) WordButton("Make it a channel", "channelsettings.makechannel", Modifier.fillMaxWidth().heightIn(min = 50.dp)) { nav.sheet = Sheet.NewChannel(chat = channel) }
            for (line in lines.filter { it.action == MenuAction.ARCHIVE || it.action == MenuAction.DELETE }) {
                WordButton(
                    line.label, if (line.action == MenuAction.ARCHIVE) "channelsettings.archive" else "channelsettings.delete",
                    Modifier.fillMaxWidth().heightIn(min = 50.dp), line.enabled, if (line.danger) ink.red else ink.text,
                ) {
                    // Its pages are gone with it.
                    if (store.tell { it.act(node, line.action) }) nav.leave { it != Page.Section("channels") }
                }
            }
        }
    }
}

/** What every task in a channel reads: its AGENTS.md. */
@Composable
fun InstructionsView(channel: String) {
    val store = LocalStore.current
    LaunchedEffect(channel, store.offline) { if (!store.offline) store.run { it.readInstructions(channel) } }
    val now = store.instructions[channel]
    PageScroll(Page.Instructions(channel)) {
        PageHead("Instructions", line = "Every task here reads these.")
        OfflineLine()
        when {
            now == null -> QuietLine("Opening…")
            now.text.isBlank() -> QuietLine("None yet.")
            else -> RichText(now.text, modifier = Modifier.tag("instructions.text"))
        }
        if (now != null) Words(now.path, Type.code, ink.faint, lines = 2, modifier = Modifier.padding(top = 10.dp))
    }
}

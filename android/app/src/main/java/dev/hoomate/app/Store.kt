package dev.hoomate.app

import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import dev.hoomate.core.AnswerChoice
import dev.hoomate.core.ArtefactInfo
import dev.hoomate.core.ChannelEdit
import dev.hoomate.core.ChannelInfo
import dev.hoomate.core.ClientListener
import dev.hoomate.core.ConnState
import dev.hoomate.core.FileToSend
import dev.hoomate.core.GroupEdit
import dev.hoomate.core.HomePage
import dev.hoomate.core.HoomateClient
import dev.hoomate.core.HoomateException
import dev.hoomate.core.MenuLine
import dev.hoomate.core.MenuNode
import dev.hoomate.core.PageFile
import dev.hoomate.core.Said
import dev.hoomate.core.TaskPage
import dev.hoomate.core.Turn
import dev.hoomate.core.checkPairing
import dev.hoomate.core.documentIsVideo
import dev.hoomate.core.documentName
import dev.hoomate.core.offlineLine
import java.io.File
import java.util.concurrent.atomic.AtomicBoolean
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/** A line at the top for a moment, some with Undo. */
class Notice(val text: String, val undo: ULong?)

/** A channel's AGENTS.md: where it is and what it says. */
data class Instructions(val path: String, val text: String)

/** A document open in the viewer, and where its text stands. */
data class OpenedDocument(val channel: String, val path: String, val state: State) {
    sealed interface State {
        data object Loading : State
        data class Ready(val text: String) : State

        /** A picture's bytes. */
        class Picture(val bytes: ByteArray) : State

        /** A video's file on this phone. */
        data class Video(val file: File) : State
        data class Refused(val reason: String) : State
    }

    val name: String get() = documentName(path)
    fun isFile(info: ArtefactInfo?) = channel == info?.channelId && path == info.path
}

/**
 * The app's one connection to the host, and the reads the screens draw from.
 *
 * Everything here goes through the shared Rust core (`dev.hoomate.core`): the connection, the
 * workspace and what each page says are the same code the desktop and the iPhone run. Kotlin only
 * draws. `scope` runs on the main thread.
 */
class Store(val sys: Sys, private val scope: CoroutineScope) : ClientListener {
    var conn by mutableStateOf<ConnState>(ConnState.Connecting)
        private set
    var paired by mutableStateOf(false)
        private set

    /**
     * Goes up with every change from the host, and twice a minute for the times ("5m"). Every read
     * touches it, so what read anything draws again.
     */
    var revision by mutableIntStateOf(0)
        private set
    val notices = mutableStateListOf<Notice>()

    /** A channel that was just made: the app opens it. */
    var made by mutableStateOf<String?>(null)

    /** What is typed in each box, by its place: a channel's or chat's id, "new", "task:…". */
    val drafts = mutableStateMapOf<String, String>()
    val instructions = mutableStateMapOf<String, Instructions>()
    var document by mutableStateOf<OpenedDocument?>(null)
        private set

    var useEmoji by kept("useEmoji", true, String::toBoolean)
    var theme by kept("theme", "System") { it }

    /** The hour the morning line in Home starts at (7, 8 or 9), or -1 for Off. */
    var morningHour by kept("morningHour", 8, String::toInt)

    /** Settings › General: what the app shows when it opens, an index into the core's list. */
    var openTo by kept("openTo", 0, String::toInt)

    /** Groups the person folded. */
    var shutGroups by kept("shutGroups", "") { it }

    /** A pairing line that a link opened the app with: the pairing page shows it, to press Connect. */
    var offered by mutableStateOf<String?>(null)

    private var client by mutableStateOf<HoomateClient?>(null)
    private val changed = AtomicBoolean()

    init {
        sys.pairing?.let(::connect)
        scope.launch {
            while (true) {
                delay(30_000)
                revision += 1
            }
        }
    }

    /** A setting of this phone only. */
    private fun <T> kept(key: String, start: T, read: (String) -> T) = object : kotlin.properties.ReadWriteProperty<Any?, T> {
        private var value by mutableStateOf(sys.pref(key)?.let { runCatching { read(it) }.getOrNull() } ?: start)
        override fun getValue(thisRef: Any?, property: kotlin.reflect.KProperty<*>) = value
        override fun setValue(thisRef: Any?, property: kotlin.reflect.KProperty<*>, value: T) {
            this.value = value
            sys.keep(key, value.toString())
        }
    }

    // ---- pairing ----

    /** Pairs with the host the line names. Gives the problem in words, or null. */
    fun pair(line: String): String? = try {
        val clean = checkPairing(line.trim())
        sys.pairing = clean
        connect(clean)
        null
    } catch (e: HoomateException) {
        words(e)
    }

    fun unpair() {
        client?.forgetLaptop()
        client = null
        sys.pairing = null
        sys.forgetPages()
        paired = false
        conn = ConnState.Connecting
        drafts.clear()
        instructions.clear()
        document = null
        revision += 1
    }

    private fun connect(line: String) {
        client?.disconnect()
        try {
            val new = HoomateClient(line, sys.client, sys.zone, sys.kept.path, this)
            client = new
            paired = true
            conn = new.state()
        } catch (e: HoomateException) {
            say(words(e))
            paired = false
        }
    }

    private var leaving: Job? = null
    private var asleep = false

    /** The app is not on the screen: soon the connection ends, which saves the battery. */
    fun paused() {
        leaving = scope.launch {
            delay(30_000)
            client?.disconnect()
            asleep = true
        }
    }

    /** The app is on the screen again, and looks at once at what is new. */
    fun resumed() {
        leaving?.cancel()
        if (asleep) sys.pairing?.let(::connect)
        asleep = false
    }

    // ---- what the client hears, on its own thread ----

    // What the connection of now says: the one before it may still speak after it ended.
    override fun onState(state: ConnState) = heard { conn = client?.state() ?: state }

    override fun onChanged() {
        // One drawing for many changes that come together.
        if (changed.getAndSet(true)) return
        heard {
            changed.set(false)
            client?.madeChannel()?.let { made = it }
        }
    }

    override fun onRefused(reason: String) = heard { say(reason) }

    override fun onInstructions(channelId: String, path: String, text: String) =
        heard { instructions[channelId] = Instructions(path, text) }

    override fun onDocument(channelId: String, path: String, text: String, picture: ByteArray) = heard {
        arrived(
            channelId, path,
            if (picture.isEmpty()) OpenedDocument.State.Ready(text) else OpenedDocument.State.Picture(picture),
        )
    }

    override fun onDocumentRefused(channelId: String, path: String, reason: String) =
        heard { arrived(channelId, path, OpenedDocument.State.Refused(reason)) }

    private fun heard(body: () -> Unit) {
        scope.launch {
            body()
            revision += 1
        }
    }

    // ---- notices ----

    /** Shows a line at the top for a moment. */
    fun say(text: String, undo: ULong? = null) {
        if (text.isEmpty()) return
        val notice = Notice(text, undo)
        notices.removeAll { it.text == text }
        notices.add(notice)
        if (notices.size > 3) notices.removeAt(0)
        scope.launch {
            delay(if (undo == null) 4_000 else 9_000)
            notices.remove(notice)
        }
    }

    fun undo(notice: Notice) {
        notices.remove(notice)
        notice.undo?.let { number -> run { it.undo(number) } }
    }

    // ---- reads ----

    /** Reads from the shared core; null before the app is paired. */
    fun <T> read(body: (HoomateClient) -> T): T? {
        revision
        return client?.let(body)
    }

    /** A read for a page: done again when anything changed, or a key did. */
    @Composable
    fun <T> live(vararg keys: Any?, body: (HoomateClient) -> T): T? = remember(revision, client, *keys) { client?.let(body) }

    val offline: Boolean get() = conn !is ConnState.Connected

    @Composable
    fun home(): HomePage? = live(morningHour) { it.home(if (morningHour < 0) null else morningHour.toUByte()) }

    fun channel(id: String): ChannelInfo? = read { it.channel(id) }
    fun artefact(id: String): ArtefactInfo? = read { it.artefact(id) }
    fun task(id: String): TaskPage? = read { it.taskPage(id) }
    fun menu(node: MenuNode): List<MenuLine> = read { it.menu(node) }.orEmpty()
    fun name(node: MenuNode): String = read { it.nameOf(node) }.orEmpty()

    // ---- what the person does (false: not sent, and a notice says why) ----

    /** Sends one request. */
    fun run(action: (HoomateClient) -> Unit): Boolean {
        val client = client ?: return false.also { say("Not paired with a laptop.") }
        return try {
            action(client)
            true
        } catch (e: HoomateException) {
            say(words(e))
            false
        }
    }

    /** Sends one request and shows what it did, with Undo where there is one. */
    fun tell(action: (HoomateClient) -> Said): Boolean = run {
        if (offline) throw HoomateException.Send(offlineLine())
        val said = action(it)
        say(said.text, said.undo)
    }

    /** Sends one request that shows by itself, if the laptop is there to take it. */
    fun tellNothing(action: (HoomateClient) -> Unit): Boolean = run {
        if (offline) throw HoomateException.Send(offlineLine())
        action(it)
    }

    /** Starts a chat and gives its id. */
    fun startChat(text: String, files: List<FileToSend> = emptyList()): String? {
        var id: String? = null
        run { id = it.startChat(text, files) }
        return id
    }

    /** Answers a question. */
    fun answer(turn: Turn, choice: AnswerChoice) {
        run { it.answer(turn, choice.id) }
    }

    /** The person leaves a page: its new results were seen. */
    fun left(page: Page) {
        val thing = page.thing ?: return
        runCatching { client?.seenOn(thing) }
    }

    fun opened(page: Page) {
        page.thing?.let { client?.opened(it) }
        // For "Where you were", the next time the app starts.
        if (page is Page.Channel) sys.keep("last", page.id)
    }

    fun save(channel: ChannelEdit): Boolean = run { it.editChannel(channel) }
    fun save(group: GroupEdit): Boolean = run { it.editGroup(group) }

    /** Runs work that may take a while away from the screen's thread. */
    fun later(work: suspend CoroutineScope.() -> Unit) {
        scope.launch(block = work)
    }

    // ---- documents ----

    /** Opens a file in the viewer: the laptop sends its text. A video plays from the phone's copy. */
    fun openDocument(channel: String, path: String, artefact: String?) {
        // A new version of the open file stands in for the old one; it doesn't blink.
        if (document?.channel != channel || document?.path != path) {
            document = OpenedDocument(channel, path, OpenedDocument.State.Loading)
        }
        val client = client ?: return
        if (documentIsVideo(path) && artefact != null) {
            scope.launch {
                arrived(
                    channel, path,
                    try {
                        OpenedDocument.State.Video(file(client, artefact))
                    } catch (e: HoomateException) {
                        OpenedDocument.State.Refused(words(e))
                    },
                )
            }
            return
        }
        try {
            client.openDocument(channel, path)
        } catch (e: HoomateException) {
            arrived(channel, path, OpenedDocument.State.Refused(words(e)))
        }
    }

    private fun arrived(channel: String, path: String, state: OpenedDocument.State) {
        val open = document ?: return
        if (open.channel == channel && open.path == path) document = open.copy(state = state)
    }

    fun closeDocument(channel: String, path: String) {
        if (document?.channel == channel && document?.path == path) document = null
    }

    /** An artefact as a file of this phone. It is there without the laptop once it was copied. */
    private suspend fun file(client: HoomateClient, artefact: String): File =
        withContext(Dispatchers.IO) { File(client.artefactFile(artefact)) }

    /** Shares an artefact, or saves a copy of it. */
    fun take(artefact: String, share: Boolean) {
        val client = client ?: return
        scope.launch {
            try {
                val file = file(client, artefact)
                if (share) sys.share(file) else sys.saveCopy(file)
            } catch (e: HoomateException) {
                say(words(e))
            }
        }
    }

    /** A file for a page in the web view. Waits for the laptop: never on the main thread. */
    fun pageFile(channel: String, page: String, url: String): PageFile? =
        runCatching { client?.pageFile(channel, page, url) }.getOrNull()

    companion object {
        fun words(e: HoomateException): String = when (e) {
            is HoomateException.Pairing -> e.reason
            is HoomateException.Send -> e.reason
            is HoomateException.Refused -> e.reason
        }
    }
}

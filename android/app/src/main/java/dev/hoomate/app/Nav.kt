package dev.hoomate.app

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import dev.hoomate.core.AskGo
import dev.hoomate.core.BarState
import dev.hoomate.core.MenuNode
import dev.hoomate.core.OpenedThing
import dev.hoomate.core.PlaceId
import dev.hoomate.core.ScheduleForm
import dev.hoomate.core.barMoved

/** A page over one of the four places. */
sealed interface Page {
    data object Scheduled : Page
    data class Channel(val id: String) : Page
    data class Task(val id: String) : Page
    data class Artefact(val id: String) : Page

    /** A file that was sent, which is no artefact. */
    data class File(val channel: String, val path: String) : Page

    /** A channel's or a chat's artefacts. */
    data class Files(val channel: String) : Page
    data class Context(val channel: String) : Page
    data object Settings : Page

    /** One settings section, by its id ("channels", "agents", …). */
    data class Section(val id: String) : Page
    data class ChannelSettings(val channel: String) : Page

    /** A channel's standing instructions. */
    data class Instructions(val channel: String) : Page

    /** What Recent keeps, and what is seen when the person leaves the page. */
    val thing: OpenedThing?
        get() = when (this) {
            is Channel -> OpenedThing.Channel(id)
            is Task -> OpenedThing.Task(id)
            is Artefact -> OpenedThing.Artefact(id)
            else -> null
        }
}

/** What comes up over the pages. */
sealed interface Sheet {
    data object Ask : Sheet
    data object Now : Sheet

    /** `fromBox`: the words came from a channel's box, which empties once they are scheduled. */
    data class Schedule(val form: ScheduleForm, val fromBox: String? = null) : Sheet
    data class Name(val node: MenuNode) : Sheet
    data class Emoji(val node: MenuNode) : Sheet
    data class Move(val node: MenuNode) : Sheet

    /** Which channel takes on what a chat can't do. */
    data class HandOver(val chat: String, val message: String) : Sheet
    data object NewGroup : Sheet

    /** In this group; or this chat becomes the channel. */
    data class NewChannel(val group: String? = null, val chat: String? = null) : Sheet
}

/** Where the person is: one of the four places, and the pages over it. */
class Nav {
    var place by mutableStateOf(PlaceId.HOME)
        private set
    val path = mutableStateListOf<Page>()
    var sheet by mutableStateOf<Sheet?>(null)

    /** The artefact whose box is open. */
    var asking by mutableStateOf<String?>(null)
        private set

    /** The bar is put away: a tap on the strip at the bottom brings it back. */
    var focus by mutableStateOf(false)

    /** The bar and its box make room for what is read, until the end, a tap or the way back up. */
    var barAway by mutableStateOf(false)
        private set

    /** How high they are, in dp. */
    var barRoom by mutableFloatStateOf(150f)

    /** The keyboard is up: the bar makes room for it. */
    var typing by mutableStateOf(false)

    /** TalkBack or a switch moves through the screen: the bar stays. */
    var barStays = false

    /** Groups and channels are being arranged. */
    var arranging by mutableStateOf(false)

    /** Goes up when the open place should scroll to its top. */
    var toTop by mutableIntStateOf(0)
        private set

    /** The web page on the screen: Back goes through its pages first, and Reload is in its options. */
    var web: OpenPage? = null

    /** Where the finger last turned round. */
    private var turned = 0.0

    val page: Page? get() = path.lastOrNull()

    /** What the app shows when it opens: an index into the core's list, whose last is where you were. */
    fun start(openTo: Int, last: String?) {
        if (openTo < places.size) place = places[openTo] else if (last != null) path.add(Page.Channel(last))
    }

    /** Goes to the top of a place. */
    fun go(to: PlaceId) {
        if (to == PlaceId.SCHEDULED) return open(Page.Scheduled)
        sheet = null
        if (place == to && path.isEmpty()) {
            toTop += 1
            return
        }
        arranging = false
        place = to
        path.clear()
        moved()
    }

    fun open(page: Page) {
        sheet = null
        if (path.lastOrNull() != page) path.add(page)
        moved()
    }

    /** Opens a file that a page or a document links to: the artefact it is, or the file. */
    fun openFile(path: String, channel: String, store: Store) {
        val id = store.read { it.artefactAt(channel, path) }
        open(if (id != null) Page.Artefact(id) else Page.File(channel, path))
    }

    private fun moved() {
        asking = null
        focus = false
        showBar()
    }

    fun ask(artefact: String?) {
        asking = artefact
        showBar()
    }

    fun showBar() {
        barAway = false
    }

    /** Puts the bar away or brings it back. It stays on the four places and over an open box. */
    fun putBar(away: Boolean) {
        barAway = away && path.isNotEmpty() && !typing && asking == null && !barStays
    }

    /**
     * The words moved to `at` of `length`, in dp: the core says whether the bar makes room.
     * `finger`: the person moved them. `feed`: it is read from its end.
     */
    fun scrolled(at: Float, length: Float, feed: Boolean, finger: Boolean) {
        if (!finger) turned = at.toDouble()
        val next = barMoved(BarState(barAway, turned), at.toDouble(), length.toDouble(), barRoom.toDouble(), feed)
        turned = next.from
        if (next.away != barAway && (finger || !next.away)) putBar(next.away)
    }

    /** Whether Back has something to do here; at the start it leaves the app. */
    val canBack: Boolean
        get() = sheet != null || path.isNotEmpty() || focus || arranging || place != PlaceId.HOME

    fun back() {
        when {
            sheet != null -> sheet = null
            focus -> focus = false
            web?.back() == true -> {}
            asking != null -> ask(null)
            path.isNotEmpty() -> {
                path.removeAt(path.lastIndex)
                moved()
            }
            arranging -> arranging = false
            else -> go(PlaceId.HOME)
        }
    }

    /** Leaves every page that `gone` names, from the top. */
    fun leave(gone: (Page) -> Boolean) {
        while (path.lastOrNull()?.let(gone) == true) path.removeAt(path.lastIndex)
        moved()
    }

    /** Goes where a row of Ask or find, or of Recent, leads. Sending is the asker's own. */
    fun follow(go: AskGo) {
        when (go) {
            is AskGo.Place -> go(go.v1)
            is AskGo.Channel -> open(Page.Channel(go.v1))
            is AskGo.Task -> open(Page.Task(go.v1))
            is AskGo.Artefact -> open(Page.Artefact(go.v1))
            AskGo.Settings -> open(Page.Settings)
            is AskGo.Fill, is AskGo.Send -> {}
        }
    }

    companion object {
        /** The four places in the bar. Scheduled is on Home. */
        val places = listOf(PlaceId.HOME, PlaceId.CHAT, PlaceId.CHANNELS, PlaceId.ARTEFACTS)
    }
}

/** The web page on the screen, for the bar. */
interface OpenPage {
    /** Goes back to the page it came from. False on the page that was opened first. */
    fun back(): Boolean
    fun reload()
}

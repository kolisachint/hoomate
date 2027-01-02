package dev.hoomate.app

import androidx.compose.foundation.Image
import androidx.compose.foundation.layout.size
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ColorFilter
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.graphics.vector.addPathNodes
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import dev.hoomate.core.MenuAction
import dev.hoomate.core.PlaceId

/**
 * The design's own line icons. The first ones are the desktop's (`chrome.rs`), the rest are drawn
 * in the same way: a 24 or 16 grid, round ends, no fill.
 */
object Glyphs {
    val home = draw("M3.5 11 12 4l8.5 7", "M5.5 9.5V20h5v-5.5h3V20h5V9.5")
    val chat = draw("M5.5 5h13A2.5 2.5 0 0 1 21 7.5v7a2.5 2.5 0 0 1-2.5 2.5H11l-4.5 3.5V17h-1A2.5 2.5 0 0 1 3 14.5v-7A2.5 2.5 0 0 1 5.5 5z")
    val channels = draw(box(4f, 4f, 7f, 7f, 2f), box(13f, 4f, 7f, 7f, 2f), box(4f, 13f, 7f, 7f, 2f), box(13f, 13f, 7f, 7f, 2f))
    val artefacts = draw(box(3.5f, 4f, 10f, 12.5f, 2f), "M16.5 7.5h2a2 2 0 0 1 2 2V18a2 2 0 0 1-2 2H10a2 2 0 0 1-2-2v-1.5M6.5 8h4M6.5 11h4")
    val bolt = draw("M13 3L5.5 13.5H11L10.5 21L18.5 10H13z")
    val clock = draw(ring(12f, 12f, 8.2f), "M12 7.5V12l3 2")
    val find = draw(ring(10.5f, 10.5f, 6.5f), "m15.5 15.5 5 5")
    val gear = draw(ring(12f, 12f, 2.8f), "M10.2 5.6L10.5 3.2L13.5 3.2L13.8 5.6L15.3 6.3L17.1 4.7L19.3 6.9L17.7 8.7L18.4 10.2L20.8 10.5L20.8 13.5L18.4 13.8L17.7 15.3L19.3 17.1L17.1 19.3L15.3 17.7L13.8 18.4L13.5 20.8L10.5 20.8L10.2 18.4L8.7 17.7L6.9 19.3L4.7 17.1L6.3 15.3L5.6 13.8L3.2 13.5L3.2 10.5L5.6 10.2L6.3 8.7L4.7 6.9L6.9 4.7L8.7 6.3z")
    val context = draw("m12 4 8.5 4.5L12 13 3.5 8.5z", "m3.5 12.5 8.5 4.5 8.5-4.5", "m3.5 16.5 8.5 4.5 8.5-4.5")
    val pin = draw("M9 4h6l-.8 6 3.3 3.5h-11L9.8 10z", "M12 13.5V20")
    val reply = draw("M9.5 7 4.5 12l5 5", "M5 12h9a5 5 0 0 1 5 5v1")
    val plus = draw("M8 3v10M3 8h10", grid = 16f)
    val save = draw("M12 4v10.5M7.5 10.5 12 15l4.5-4.5", "M4.5 15.5V18a2 2 0 0 0 2 2h11a2 2 0 0 0 2-2v-2.5")
    val share = draw("M12 14.5V4M7.5 8 12 3.5 16.5 8", "M8 11H6.5a2 2 0 0 0-2 2v5a2 2 0 0 0 2 2h11a2 2 0 0 0 2-2v-5a2 2 0 0 0-2-2H16")
    val play = draw("M8 5.5v13l10.5-6.5z")
    val send = draw("M8 13V3M4 7l4-4 4 4", grid = 16f, bold = 1.5f)
    val check = draw("m5 12.5 4.5 4.5L19 7.5", bold = 1.2f)
    val more = draw(ring(5f, 12f, 0.9f), ring(12f, 12f, 0.9f), ring(19f, 12f, 0.9f))
    val down = draw("m4 6 4 4 4-4", grid = 16f)
    val right = draw("m6 3 5 5-5 5", grid = 16f)
    val back = draw("M10 3.5L5.5 8L10 12.5", grid = 16f)
    val close = draw("M4.5 4.5L11.5 11.5M11.5 4.5L4.5 11.5", grid = 16f)
    val attach = draw("M11.5 7.5L7.2 11.8A2.5 2.5 0 0 1 3.7 8.3L8.6 3.4A1.7 1.7 0 0 1 11 5.8L6.4 10.4A0.8 0.8 0 0 1 5.3 9.3L9.2 5.4", grid = 16f)
    val focus = draw("M9.5 2.5H13.5V6.5M13.5 2.5L9 7M6.5 13.5H2.5V9.5M2.5 13.5L7 9", grid = 16f)

    val pencil = draw("M4.5 19.5l1-4L16 5a2.1 2.1 0 0 1 3 3L8.5 18.5z", "M14 7l3 3")
    val smile = draw(ring(12f, 12f, 8.2f), "M8.5 14a4.2 4.2 0 0 0 7 0M9.2 9.6v.2M14.8 9.6v.2")
    val up = draw("M12 19V5M6.5 10.5 12 5l5.5 5.5")
    val descend = draw("M12 5v14M6.5 13.5 12 19l5.5-5.5")
    val folder = draw("M3.5 7a2 2 0 0 1 2-2h4l2 2.5h7a2 2 0 0 1 2 2V17a2 2 0 0 1-2 2h-13a2 2 0 0 1-2-2z")
    val trash = draw("M4.5 7h15M9.5 7V4.5h5V7M6.5 7l.8 12.5h9.4L17.5 7M10.2 10.5v5.5M13.8 10.5v5.5")
    val archive = draw(box(3.5f, 4.5f, 17f, 4.5f, 1.2f), "M5 9v8.5a2 2 0 0 0 2 2h10a2 2 0 0 0 2-2V9M10 13h4")
    val sparkles = draw("M11 4l1.7 5L17.5 11l-4.8 1.9L11 18l-1.8-5.1L4.5 11l4.7-2z", "M18 15.5v4M16 17.5h4")
    val bookmark = draw("M7 4.5h10V20l-5-3.8L7 20z")
    val stop = draw(ring(12f, 12f, 8.2f), box(9.2f, 9.2f, 5.6f, 5.6f, 1f))
    val pulse = draw("M3.5 12h4l2.5-6 4 12 2.5-6h4")
    val again = draw("M19 12a7 7 0 1 1-2.2-5.1M19.3 4v4h-4")
    val repeat = draw("M5 11a7 7 0 1 1 1.5 5M4.7 19.5v-4h4", "M12 8v4l2.5 1.5")
    val terminal = draw(box(3.5f, 5f, 17f, 14f, 2f), "m7 9.5 3 2.5-3 2.5M12 15h4.5")
    val minus = draw(ring(12f, 12f, 8.2f), "M8.5 12h7")
    val undo = draw("M8.5 5 4.5 9l4 4", "M5 9h9a5 5 0 0 1 0 10h-3")
    val list = draw("M9.5 6.5h10M9.5 12h10M9.5 17.5h10", "m4 6.5 1.2 1.2L7.3 5.4M4 12l1.2 1.2 2.1-2.3M4 17.5l1.2 1.2 2.1-2.3")
    val copy = draw(box(8f, 8f, 12f, 12f, 2f), "M16 8V6a2 2 0 0 0-2-2H6a2 2 0 0 0-2 2v8a2 2 0 0 0 2 2h2")
    val branch = draw(ring(7f, 6f, 2f), ring(7f, 18f, 2f), ring(17f, 8f, 2f), "M7 8v8M17 10a5 5 0 0 1-5 5H9.5")
    val picture = draw(box(3.5f, 5f, 17f, 14f, 2f), ring(8.5f, 10f, 1.5f), "m5 17.5 4.5-4 3 2.5 3.5-3.5 4 4")
    val person = draw(ring(12f, 8.5f, 3.7f), "M4.8 19.5a7.3 7.3 0 0 1 14.4 0")
    val keyboard = draw(box(3f, 5f, 18f, 10f, 2f), "M6.5 8.5h.1M10 8.5h.1M13.5 8.5h.1M17 8.5h.1M8 12h8M9.5 18l2.5 2.5 2.5-2.5")
    val dot = draw(ring(12f, 12f, 7f), ring(12f, 12f, 2.6f))
    val circle = draw(ring(12f, 12f, 7f))

    private fun ring(x: Float, y: Float, r: Float) =
        "M${x - r} ${y}a$r $r 0 1 0 ${2 * r} 0a$r $r 0 1 0 ${-2 * r} 0z"

    private fun box(x: Float, y: Float, w: Float, h: Float, r: Float) =
        "M${x + r} ${y}h${w - 2 * r}a$r $r 0 0 1 $r ${r}v${h - 2 * r}a$r $r 0 0 1 ${-r} ${r}" +
            "h${-(w - 2 * r)}a$r $r 0 0 1 ${-r} ${-r}v${-(h - 2 * r)}a$r $r 0 0 1 $r ${-r}z"

    private fun draw(vararg shapes: String, grid: Float = 24f, bold: Float = 1f): ImageVector {
        val icon = ImageVector.Builder(
            defaultWidth = 24.dp, defaultHeight = 24.dp, viewportWidth = grid, viewportHeight = grid,
        )
        for (shape in shapes) {
            icon.addPath(
                addPathNodes(shape), stroke = SolidColor(Color.Black), strokeLineWidth = grid * 0.07f * bold,
                strokeLineCap = StrokeCap.Round, strokeLineJoin = StrokeJoin.Round,
            )
        }
        return icon.build()
    }
}

/** An icon in one colour. Its name is for who can't see it; without one it is only a picture. */
@Composable
fun Glyph(icon: ImageVector, color: Color = ink.muted, size: Dp = 20.dp, modifier: Modifier = Modifier, name: String? = null) {
    Image(icon, name, modifier.size(size), colorFilter = ColorFilter.tint(color))
}

val PlaceId.icon: ImageVector
    get() = when (this) {
        PlaceId.HOME -> Glyphs.home
        PlaceId.CHAT -> Glyphs.chat
        PlaceId.CHANNELS -> Glyphs.channels
        PlaceId.ARTEFACTS -> Glyphs.artefacts
        PlaceId.SCHEDULED -> Glyphs.clock
    }

val MenuAction.icon: ImageVector
    get() = when (this) {
        MenuAction.RENAME -> Glyphs.pencil
        MenuAction.CHANGE_EMOJI -> Glyphs.smile
        MenuAction.NEW_CHANNEL -> Glyphs.plus
        MenuAction.SETTINGS -> Glyphs.gear
        MenuAction.MOVE_UP -> Glyphs.up
        MenuAction.MOVE_DOWN -> Glyphs.descend
        MenuAction.MOVE_TO -> Glyphs.folder
        MenuAction.REMOVE, MenuAction.DELETE, MenuAction.DELETE_CHECKPOINT, MenuAction.REMOVE_ARTEFACT,
        MenuAction.DROP -> Glyphs.trash
        MenuAction.ARCHIVE -> Glyphs.archive
        MenuAction.START_FRESH -> Glyphs.sparkles
        MenuAction.CONTEXT -> Glyphs.context
        MenuAction.SAVE_CHECKPOINT -> Glyphs.bookmark
        MenuAction.ARTEFACTS -> Glyphs.artefacts
        MenuAction.MAKE_CHANNEL -> Glyphs.channels
        MenuAction.STOP -> Glyphs.stop
        MenuAction.RESUME -> Glyphs.play
        MenuAction.CHECK -> Glyphs.pulse
        MenuAction.RESTART -> Glyphs.again
        MenuAction.REPEAT -> Glyphs.repeat
        MenuAction.COPY_SESSION -> Glyphs.terminal
        MenuAction.PIN, MenuAction.UNPIN -> Glyphs.pin
        MenuAction.FORGET -> Glyphs.minus
        MenuAction.PUT_BACK, MenuAction.GO_BACK -> Glyphs.undo
        MenuAction.OPEN_TASK -> Glyphs.list
        MenuAction.COPY_TEXT -> Glyphs.copy
        MenuAction.SAVE_COPY -> Glyphs.save
        MenuAction.SHARE -> Glyphs.share
        MenuAction.BRANCH -> Glyphs.branch
    }

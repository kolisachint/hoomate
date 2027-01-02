package dev.hoomate.app

import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.material3.LocalContentColor
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.sp
import dev.hoomate.core.Alive
import dev.hoomate.core.FileKind
import dev.hoomate.core.StateMark

/**
 * The colours of hoomate v9, light and dark: the same as the desktop's (`theme.rs`) and the
 * iPhone's. One accent (indigo) and one colour for what waits on the person (amber).
 */
@Immutable
class Ink(
    val dark: Boolean,
    val accent: Color,
    /** Words and icons on the accent. */
    val onAccent: Color,
    val bg: Color,
    val panel: Color,
    /** The agent's bubble. */
    val surface: Color,
    /** The person's bubble, and what is picked. */
    val selection: Color,
    /** Cards, lists and the boxes. */
    val card: Color,
    val border: Color,
    val text: Color,
    val muted: Color,
    val faint: Color,
    val amber: Color,
    val amberSoft: Color,
    val amberLine: Color,
    val green: Color,
    val red: Color,
    private val page: Color,
    private val table: Color,
    private val picture: Color,
    private val video: Color,
) {
    /** The colour of a kind of artefact, for its tag. */
    fun of(kind: FileKind): Color = when (kind) {
        FileKind.DOCUMENT -> accent
        FileKind.PAGE -> page
        FileKind.TABLE -> table
        FileKind.PICTURE -> picture
        FileKind.VIDEO -> video
        FileKind.OTHER -> muted
    }

    fun of(mark: StateMark): Color = when (mark) {
        StateMark.WORKING, StateMark.IN_LINE, StateMark.NEW -> accent
        StateMark.NEEDS_YOU, StateMark.STUCK -> amberLine
        StateMark.STOPPED -> red
        StateMark.FINISHED -> faint
    }

    /** How a running agent is. Only one that does something has the bright colour. */
    fun of(alive: Alive): Color = when (alive) {
        Alive.WORKING -> accent
        Alive.QUIET -> muted
        Alive.STUCK -> amber
        Alive.AWAY -> faint
    }

    /** The edge of a card that waits on the person. */
    val waits: Color get() = amberLine.copy(alpha = 0.55f)
}

private fun hex(rgb: Long) = Color(0xFF000000 or rgb)

private val Light = Ink(
    dark = false,
    accent = hex(0x4B45C0), onAccent = hex(0xFFFFFF),
    bg = hex(0xFDFCFA), panel = hex(0xF6F4EF), surface = hex(0xEFECE5),
    selection = hex(0xE9E7F6), card = hex(0xFFFEFC), border = hex(0xE4E0D7),
    text = hex(0x1C1D20), muted = hex(0x6A6B72), faint = hex(0x706F68),
    amber = hex(0xB45309), amberSoft = hex(0xFEF6E0), amberLine = hex(0xC07A10),
    green = hex(0x15803D), red = hex(0xB91C1C),
    page = hex(0xC2410C), table = hex(0x0B6477), picture = hex(0x2B8A3E), video = hex(0xA61E4D),
)

private val Dark = Ink(
    dark = true,
    accent = hex(0xA5A0F5), onAccent = hex(0x15132E),
    bg = hex(0x18181B), panel = hex(0x1D1D21), surface = hex(0x242429),
    selection = hex(0x2D2B45), card = hex(0x1E1E22), border = hex(0x303037),
    text = hex(0xECECEF), muted = hex(0x9D9DA7), faint = hex(0x93939D),
    amber = hex(0xFBBF24), amberSoft = hex(0x2E2310), amberLine = hex(0xE3A33B),
    green = hex(0x4ADE80), red = hex(0xF87171),
    page = hex(0xF59E6B), table = hex(0x66D9E8), picture = hex(0x7BD88F), video = hex(0xF783AC),
)

private val LocalInk = staticCompositionLocalOf { Light }

val ink: Ink
    @Composable get() = LocalInk.current

/** The sizes of words, in the person's own text size. */
object Type {
    val large = TextStyle(fontSize = 29.sp, lineHeight = 34.sp, fontWeight = FontWeight.Bold, letterSpacing = (-0.3).sp)
    val title = TextStyle(fontSize = 21.sp, lineHeight = 26.sp, fontWeight = FontWeight.Bold)
    val head = TextStyle(fontSize = 16.5.sp, lineHeight = 22.sp, fontWeight = FontWeight.SemiBold)
    val body = TextStyle(fontSize = 15.5.sp, lineHeight = 21.5.sp)
    val sub = TextStyle(fontSize = 14.sp, lineHeight = 19.sp)
    val note = TextStyle(fontSize = 13.sp, lineHeight = 17.5.sp)
    val small = TextStyle(fontSize = 11.5.sp, lineHeight = 15.sp)
    val code = TextStyle(fontSize = 13.sp, lineHeight = 18.sp, fontFamily = FontFamily.Monospace)
}

/** Words on a page. */
@Composable
fun Words(
    text: String,
    style: TextStyle = Type.body,
    color: Color = Color.Unspecified,
    weight: FontWeight? = null,
    lines: Int = Int.MAX_VALUE,
    align: TextAlign? = null,
    modifier: Modifier = Modifier,
    cut: TextOverflow = TextOverflow.Ellipsis,
) {
    Text(
        text, modifier, color = if (color == Color.Unspecified) ink.text else color, style = style,
        fontWeight = weight, maxLines = lines, overflow = cut, textAlign = align,
    )
}

/** Whether the app draws in dark: the person's choice in Settings, else the phone's. */
@Composable
fun isDark(theme: String): Boolean = when (theme) {
    "Light" -> false
    "Dark" -> true
    else -> isSystemInDarkTheme()
}

@Composable
fun HoomateTheme(dark: Boolean, content: @Composable () -> Unit) {
    val ink = if (dark) Dark else Light
    val base = if (dark) darkColorScheme() else lightColorScheme()
    // What Material draws itself (menus, switches, the pickers) takes the same colours.
    val scheme = base.copy(
        primary = ink.accent, onPrimary = ink.onAccent,
        primaryContainer = ink.selection, onPrimaryContainer = ink.text,
        secondaryContainer = ink.selection, onSecondaryContainer = ink.text,
        tertiaryContainer = ink.selection, onTertiaryContainer = ink.text,
        background = ink.bg, onBackground = ink.text,
        surface = ink.card, onSurface = ink.text, surfaceTint = ink.card,
        surfaceVariant = ink.panel, onSurfaceVariant = ink.muted,
        surfaceContainerLowest = ink.card, surfaceContainerLow = ink.card,
        surfaceContainer = ink.card, surfaceContainerHigh = ink.card, surfaceContainerHighest = ink.surface,
        outline = ink.faint, outlineVariant = ink.border, error = ink.red,
    )
    MaterialTheme(colorScheme = scheme) {
        CompositionLocalProvider(LocalInk provides ink, LocalContentColor provides ink.text, content = content)
    }
}

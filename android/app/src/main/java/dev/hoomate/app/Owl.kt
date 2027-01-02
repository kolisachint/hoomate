package dev.hoomate.app

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.layout.size
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.drawscope.scale
import androidx.compose.ui.graphics.drawscope.translate
import androidx.compose.ui.graphics.vector.PathParser
import androidx.compose.ui.unit.Dp

private val PARTS = listOf(
    // assets/brand/logo/svg/mark-color.svg
    "M212 236a86 86 0 0 1 172 0V366C388 342 396 322 408 306A20 20 0 0 1 434 298C462 308 484 326 502 344C540 337 588 337 632 350C652 330 676 312 704 301A20 20 0 0 1 730 311C738 340 738 372 732 408C784 464 812 540 812 628V812a62 62 0 0 1-62 62H692a62 62 0 0 1-62-62V806a118 104 0 0 0-236 0V812a62 62 0 0 1-62 62H274a62 62 0 0 1-62-62Z" to Color(0xFF4B45C0),
    "M318 532a98 98 0 1 0 196 0a98 98 0 1 0 -196 0ZM530 532a98 98 0 1 0 196 0a98 98 0 1 0 -196 0Z" to Color(0xFFFDFCFA),
    "M421 498a25 25 0 1 0 50 0a25 25 0 1 0 -50 0ZM633 498a25 25 0 1 0 50 0a25 25 0 1 0 -50 0Z" to Color(0xFF4B45C0),
    "M490 634h64a13 13 0 0 1 10 21l-32 42a13 13 0 0 1-20 0l-32-42a13 13 0 0 1 10-21Z" to Color(0xFFF59E0B),
)

/** hoomate's mark. */
@Composable
fun Owl(high: Dp) {
    val parts = remember { PARTS.map { (line, color) -> PathParser().parsePathString(line).toPath() to color } }
    Canvas(Modifier.size(high * 600 / 724, high)) {
        scale(size.height / 724f, androidx.compose.ui.geometry.Offset.Zero) {
            translate(-212f, -150f) { for ((path, color) in parts) drawPath(path, color) }
        }
    }
}

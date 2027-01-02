package dev.hoomate.app

import android.graphics.BitmapFactory
import android.graphics.ImageDecoder
import android.graphics.SurfaceTexture
import android.graphics.drawable.Animatable
import android.graphics.drawable.Drawable
import android.media.MediaPlayer
import android.os.Build
import android.view.Surface
import android.view.TextureView
import android.widget.ImageView
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.gestures.detectTransformGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.Slider
import androidx.compose.material3.SliderDefaults
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalResources
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.core.graphics.drawable.toDrawable
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LifecycleEventEffect
import java.io.File
import java.nio.ByteBuffer
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.withContext

// Pictures and videos, to look at.

/** A picture: two fingers or a double tap come closer. An animation plays. */
@Composable
fun PictureView(bytes: ByteArray, name: String, room: PaddingValues) {
    val nav = LocalNav.current
    val resources = LocalResources.current
    // Null until it is read; a failure when it can't be.
    val read by produceState<Result<Drawable>?>(null, bytes) {
        value = withContext(Dispatchers.IO) { runCatching { drawable(bytes, resources) } }
    }
    val picture = read ?: return
    val drawable = picture.getOrNull() ?: return DocumentNote("$name can't be shown here. Share sends it to an app that can.", room)
    var zoom by remember(bytes) { mutableFloatStateOf(1f) }
    var moved by remember(bytes) { mutableStateOf(Offset.Zero) }
    Box(
        Modifier.fillMaxSize().padding(room).pointerInput(bytes) {
            detectTapGestures(
                onTap = { nav.putBar(!nav.barAway) },
                onDoubleTap = { at ->
                    if (zoom > 1f) {
                        zoom = 1f
                        moved = Offset.Zero
                    } else {
                        zoom = 2.5f
                        moved = (Offset(size.width / 2f, size.height / 2f) - at) * 1.5f
                    }
                },
            )
        }.pointerInput(bytes) {
            detectTransformGestures { center, pan, by, _ ->
                val new = (zoom * by).coerceIn(1f, 8f)
                val from = center - Offset(size.width / 2f, size.height / 2f)
                val to = (moved - from) * (new / zoom) + from + pan
                zoom = new
                // The picture never leaves the screen.
                val w = size.width * (new - 1) / 2
                val h = size.height * (new - 1) / 2
                moved = Offset(to.x.coerceIn(-w, w), to.y.coerceIn(-h, h))
            }
        }.semantics { contentDescription = name }.tag("document.picture"),
        Alignment.Center,
    ) {
        AndroidView(
            { ImageView(it).apply { scaleType = ImageView.ScaleType.FIT_CENTER } },
            // The name and the tag are on the box: an Android view has its own.
            Modifier.fillMaxSize().graphicsLayer {
                scaleX = zoom
                scaleY = zoom
                translationX = moved.x
                translationY = moved.y
            },
        ) { view ->
            if (view.drawable !== drawable) {
                view.setImageDrawable(drawable)
                (drawable as? Animatable)?.start()
            }
        }
    }
}

private fun drawable(bytes: ByteArray, resources: android.content.res.Resources): Drawable {
    if (Build.VERSION.SDK_INT >= 28) {
        return ImageDecoder.decodeDrawable(ImageDecoder.createSource(ByteBuffer.wrap(bytes))) { decoder, info, _ ->
            decoder.setTargetSampleSize(sampled(info.size.width, info.size.height))
        }
    }
    val size = BitmapFactory.Options().apply { inJustDecodeBounds = true }
    BitmapFactory.decodeByteArray(bytes, 0, bytes.size, size)
    val bitmap = BitmapFactory.decodeByteArray(bytes, 0, bytes.size, BitmapFactory.Options().apply { inSampleSize = sampled(size.outWidth, size.outHeight) })
    return requireNotNull(bitmap).toDrawable(resources)
}

/** A video. A tap plays it or holds it, and the line under it moves through it. */
@Composable
fun VideoView(file: File, room: PaddingValues) {
    var broken by remember(file) { mutableStateOf(false) }
    if (broken) return DocumentNote("${file.name} can't be played here. Share sends it to an app that can.", room)
    val player = remember(file) { MediaPlayer() }
    // Its shape, once it is known.
    var shape by remember(file) { mutableFloatStateOf(0f) }
    var playing by remember(file) { mutableStateOf(false) }
    var at by remember(file) { mutableFloatStateOf(0f) }
    DisposableEffect(file) {
        player.setOnPreparedListener {
            if (it.videoHeight > 0) shape = it.videoWidth.toFloat() / it.videoHeight else broken = true
            // Its first picture, before it plays.
            it.seekTo(1)
        }
        player.setOnCompletionListener { playing = false }
        player.setOnErrorListener { _, _, _ ->
            broken = true
            true
        }
        runCatching {
            player.setDataSource(file.path)
            player.prepareAsync()
        }.onFailure { broken = true }
        onDispose { player.release() }
    }
    LaunchedEffect(playing) {
        while (playing) {
            if (player.duration > 0) at = player.currentPosition.toFloat() / player.duration
            delay(200)
        }
    }
    // Out of sight it holds.
    LifecycleEventEffect(Lifecycle.Event.ON_STOP) {
        if (playing) player.pause()
        playing = false
    }
    fun tap() {
        if (shape == 0f) return
        if (playing) player.pause() else player.start()
        playing = !playing
    }
    Column(
        Modifier.fillMaxSize().padding(room).semantics { contentDescription = file.name }.tag("document.video"),
        Arrangement.Center, Alignment.CenterHorizontally,
    ) {
        Box(
            Modifier.weight(1f, fill = false).aspectRatio(if (shape > 0f) shape else 16f / 9f)
                .clickable(role = Role.Button, onClickLabel = if (playing) "Hold" else "Play", onClick = ::tap),
            Alignment.Center,
        ) {
            AndroidView({ context ->
                TextureView(context).apply {
                    surfaceTextureListener = object : TextureView.SurfaceTextureListener {
                        override fun onSurfaceTextureAvailable(texture: SurfaceTexture, w: Int, h: Int) {
                            // The page may be closed by now, and the player with it.
                            runCatching { player.setSurface(Surface(texture)) }
                        }
                        override fun onSurfaceTextureSizeChanged(texture: SurfaceTexture, w: Int, h: Int) {}
                        override fun onSurfaceTextureDestroyed(texture: SurfaceTexture) = true
                        override fun onSurfaceTextureUpdated(texture: SurfaceTexture) {}
                    }
                }
            }, Modifier.fillMaxSize())
            if (!playing && shape > 0f) {
                Box(Modifier.size(72.dp).clip(CircleShape).background(Color.Black.copy(alpha = 0.55f)).tag("video.play"), Alignment.Center) {
                    Glyph(Glyphs.play, Color.White, 34.dp, name = "Play")
                }
            }
        }
        Slider(
            at, {
                at = it
                player.seekTo((it * player.duration).toInt())
            },
            Modifier.padding(horizontal = 16.dp).widthIn(max = 720.dp).semantics { contentDescription = "Place in the video" }, enabled = shape > 0f,
            colors = SliderDefaults.colors(ink.accent, ink.accent, inactiveTrackColor = ink.border),
        )
    }
}

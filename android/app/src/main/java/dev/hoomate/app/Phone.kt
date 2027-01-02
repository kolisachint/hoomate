package dev.hoomate.app

import android.app.Activity
import android.content.ActivityNotFoundException
import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.content.Intent
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.ImageDecoder
import android.net.Uri
import android.os.Build
import android.provider.OpenableColumns
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import android.util.Base64
import android.webkit.MimeTypeMap
import android.webkit.WebStorage
import android.widget.Toast
import androidx.activity.ComponentActivity
import androidx.activity.result.ActivityResultLauncher
import androidx.activity.result.PickVisualMediaRequest
import androidx.activity.result.contract.ActivityResultContracts
import androidx.core.content.ContextCompat
import androidx.core.content.FileProvider
import androidx.core.content.edit
import androidx.core.net.toUri
import java.io.ByteArrayOutputStream
import java.io.File
import java.security.KeyStore
import java.util.TimeZone
import java.util.concurrent.Executors
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

/** The longest side of a picture, in pixels: more only costs memory. */
private const val MOST = 4096

/** What the screens need from Android. */
class Phone(private val context: Context) : Sys {
    override val version: String = BuildConfig.VERSION_NAME
    override val client = "hoomate-android $version (${Build.MODEL}, Android ${Build.VERSION.RELEASE})"
    override val zone: String get() = TimeZone.getDefault().id
    override val kept: File = File(context.filesDir, "kept")

    private val prefs = context.getSharedPreferences("hoomate", Context.MODE_PRIVATE)
    private val work = Executors.newSingleThreadExecutor()

    // ---- the screen that is there, for what needs one ----

    private var activity: ComponentActivity? = null
    private var photos: ActivityResultLauncher<PickVisualMediaRequest>? = null
    private var files: ActivityResultLauncher<Array<String>>? = null
    private var copies: ActivityResultLauncher<Intent>? = null
    private var picked: ((List<Pick>) -> Unit)? = null
    private var copying: File? = null

    /** Before the screen starts. */
    fun arrive(activity: ComponentActivity) {
        this.activity = activity
        photos = activity.registerForActivityResult(ActivityResultContracts.PickMultipleVisualMedia(10)) { uris ->
            picked?.invoke(uris.mapIndexed { i, uri -> Pick("Photo ${i + 1}.jpg", size(uri), true) { photo(uri) } })
            picked = null
        }
        files = activity.registerForActivityResult(ActivityResultContracts.OpenMultipleDocuments()) { uris ->
            picked?.invoke(uris.map { uri -> Pick(name(uri), size(uri), false) { bytes(uri) } })
            picked = null
        }
        copies = activity.registerForActivityResult(ActivityResultContracts.StartActivityForResult()) { result ->
            val file = copying
            copying = null
            val to = result.data?.data?.takeIf { result.resultCode == Activity.RESULT_OK }
            if (file != null && to != null) work.execute { write(file, to) }
        }
    }

    fun leave(activity: ComponentActivity) {
        if (this.activity === activity) this.activity = null
    }

    override fun pick(photos: Boolean, done: (List<Pick>) -> Unit) {
        picked = done
        reach {
            if (photos) this.photos?.launch(PickVisualMediaRequest(ActivityResultContracts.PickVisualMedia.ImageOnly))
            else files?.launch(arrayOf("*/*"))
        }
    }

    override fun share(file: File) {
        val uri = FileProvider.getUriForFile(context, "${context.packageName}.files", file)
        val send = Intent(Intent.ACTION_SEND).setType(kind(file)).putExtra(Intent.EXTRA_STREAM, uri).addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
        // The sheet shows a preview of the file only when it can read it too.
        send.clipData = ClipData.newRawUri(file.name, uri)
        reach { activity?.startActivity(Intent.createChooser(send, null)) }
    }

    override fun saveCopy(file: File) {
        copying = file
        reach {
            copies?.launch(
                Intent(Intent.ACTION_CREATE_DOCUMENT).addCategory(Intent.CATEGORY_OPENABLE).setType(kind(file)).putExtra(Intent.EXTRA_TITLE, file.name),
            )
        }
    }

    override fun open(url: String) = reach {
        activity?.startActivity(Intent(Intent.ACTION_VIEW, url.toUri()).addCategory(Intent.CATEGORY_BROWSABLE))
    }

    private fun reach(start: () -> Unit) {
        try {
            start()
        } catch (_: ActivityNotFoundException) {
            tell("No app on this phone opens it.")
        }
    }

    private fun tell(words: String) = ContextCompat.getMainExecutor(context).execute { Toast.makeText(context, words, Toast.LENGTH_LONG).show() }

    private fun write(file: File, to: Uri) {
        val done = runCatching {
            context.contentResolver.openOutputStream(to, "wt")!!.use { out -> file.inputStream().use { it.copyTo(out) } }
        }.isSuccess
        tell(if (done) "Saved a copy" else "The copy could not be saved.")
    }

    private fun kind(file: File): String =
        MimeTypeMap.getSingleton().getMimeTypeFromExtension(file.extension.lowercase())
            ?: if (file.extension.equals("md", true)) "text/markdown" else "application/octet-stream"

    // ---- what was picked ----

    private fun column(uri: Uri, name: String): String? = runCatching {
        context.contentResolver.query(uri, arrayOf(name), null, null, null)?.use { if (it.moveToFirst()) it.getString(0) else null }
    }.getOrNull()

    private fun name(uri: Uri) = column(uri, OpenableColumns.DISPLAY_NAME)?.ifBlank { null } ?: "File"
    private fun size(uri: Uri) = column(uri, OpenableColumns.SIZE)?.toLongOrNull() ?: 0L
    private fun bytes(uri: Uri): ByteArray? = runCatching { context.contentResolver.openInputStream(uri)?.use { it.readBytes() } }.getOrNull()

    /** A photo as a JPEG, which every model reads. */
    private fun photo(uri: Uri): ByteArray? = runCatching {
        val bitmap = if (Build.VERSION.SDK_INT >= 28) {
            ImageDecoder.decodeBitmap(ImageDecoder.createSource(context.contentResolver, uri)) { decoder, info, _ ->
                decoder.allocator = ImageDecoder.ALLOCATOR_SOFTWARE
                decoder.setTargetSampleSize(sampled(info.size.width, info.size.height))
            }
        } else {
            val bytes = bytes(uri) ?: return null
            val size = BitmapFactory.Options().apply { inJustDecodeBounds = true }
            BitmapFactory.decodeByteArray(bytes, 0, bytes.size, size)
            BitmapFactory.decodeByteArray(bytes, 0, bytes.size, BitmapFactory.Options().apply { inSampleSize = sampled(size.outWidth, size.outHeight) })
        }
        ByteArrayOutputStream().also { bitmap.compress(Bitmap.CompressFormat.JPEG, 80, it) }.toByteArray()
    }.getOrNull()

    // ---- small things ----

    override fun pref(key: String): String? = prefs.getString(key, null)
    override fun keep(key: String, value: String) = prefs.edit { putString(key, value) }

    private val clipboard get() = context.getSystemService(ClipboardManager::class.java)
    override fun copy(text: String) = clipboard.setPrimaryClip(ClipData.newPlainText("hoomate", text))
    override fun pasted(): String? = clipboard.primaryClip?.takeIf { it.itemCount > 0 }?.getItemAt(0)?.coerceToText(context)?.toString()

    override fun forgetPages() = WebStorage.getInstance().deleteAllData()

    // ---- the pairing line ----

    /** Kept as the phone's own key wrote it; the key never leaves the phone's key store. */
    override var pairing: String?
        get() = prefs.getString("pairing", null)?.let { line ->
            runCatching {
                val bytes = Base64.decode(line, Base64.NO_WRAP)
                val cipher = Cipher.getInstance(CIPHER)
                cipher.init(Cipher.DECRYPT_MODE, key(), GCMParameterSpec(128, bytes, 0, 12))
                String(cipher.doFinal(bytes, 12, bytes.size - 12))
            }.getOrNull()
        }
        set(line) {
            val kept = line?.let {
                val cipher = Cipher.getInstance(CIPHER)
                cipher.init(Cipher.ENCRYPT_MODE, key())
                Base64.encodeToString(cipher.iv + cipher.doFinal(it.toByteArray()), Base64.NO_WRAP)
            }
            prefs.edit { putString("pairing", kept) }
        }

    private fun key(): SecretKey {
        val store = KeyStore.getInstance("AndroidKeyStore").apply { load(null) }
        (store.getKey(KEY, null) as? SecretKey)?.let { return it }
        val maker = KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, "AndroidKeyStore")
        maker.init(
            KeyGenParameterSpec.Builder(KEY, KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT)
                .setBlockModes(KeyProperties.BLOCK_MODE_GCM).setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE).build(),
        )
        return maker.generateKey()
    }

    private companion object {
        const val KEY = "hoomate.pairing"
        const val CIPHER = "AES/GCM/NoPadding"
    }
}

/** By how much a picture of this size is made smaller as it is read: a power of two. */
internal fun sampled(w: Int, h: Int): Int {
    var by = 1
    while (maxOf(w, h) / by > MOST) by *= 2
    return by
}

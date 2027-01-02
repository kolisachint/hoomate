package dev.hoomate.app

import java.io.File

/** A file the person picked. Its bytes are read only once its size is known to fit. */
class Pick(val name: String, val size: Long, val picture: Boolean, val read: () -> ByteArray?)

/** What the app needs from Android. The screens know only this. */
interface Sys {
    /** "hoomate-android 0.1.25 (Pixel 9, Android 16)", for the host's log. */
    val client: String
    val version: String
    val zone: String

    /** Where the phone keeps what it saw last, for when the laptop is away. Out of the backups. */
    val kept: File

    fun pref(key: String): String?
    fun keep(key: String, value: String)

    /** The pairing line holds the host's token, so it is kept encrypted. */
    var pairing: String?

    fun copy(text: String)
    fun pasted(): String?

    /** Opens a web address outside the app. */
    fun open(url: String)
    fun pick(photos: Boolean, done: (List<Pick>) -> Unit)
    fun share(file: File)
    fun saveCopy(file: File)

    /** Forgets what every channel's pages remember. */
    fun forgetPages()
}

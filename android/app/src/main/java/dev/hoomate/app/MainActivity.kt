package dev.hoomate.app

import android.app.Application
import android.content.Intent
import android.os.Bundle
import android.view.accessibility.AccessibilityManager
import androidx.activity.ComponentActivity
import androidx.activity.SystemBarStyle
import androidx.activity.compose.BackHandler
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.compose.foundation.layout.Box
import androidx.compose.runtime.SideEffect
import androidx.compose.ui.ExperimentalComposeUiApi
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.testTagsAsResourceId
import dev.hoomate.core.registerReaderFont
import java.io.File
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.MainScope
import kotlinx.coroutines.launch

/** The app's one store and place, which outlive the screen they are drawn on. */
class HoomateApp : Application() {
    val phone by lazy { Phone(this) }
    private val scope = MainScope()
    val store by lazy { Store(phone, scope) }
    val nav by lazy { Nav().apply { start(store.openTo, phone.pref("last")) } }

    override fun onCreate() {
        super.onCreate()
        // Diagrams are measured with the phone's own face.
        scope.launch(Dispatchers.IO) {
            runCatching { registerReaderFont(File("/system/fonts/Roboto-Regular.ttf").readBytes(), "Roboto") }
        }
    }
}

class MainActivity : ComponentActivity() {
    private val app get() = application as HoomateApp

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        app.phone.arrive(this)
        if (savedInstanceState == null) offered(intent)
        setContent {
            val (store, nav) = app.store to app.nav
            val dark = isDark(store.theme)
            SideEffect {
                // Only a phone with three buttons at the bottom colours them.
                enableEdgeToEdge(SystemBarStyle.auto(0, 0) { dark }, SystemBarStyle.auto(0xE6FDFCFA.toInt(), 0xE618181B.toInt()) { dark })
            }
            HoomateTheme(dark) {
                BackHandler(store.paired && nav.canBack) { nav.back() }
                // The names that a test finds things by show as ids outside too.
                @OptIn(ExperimentalComposeUiApi::class)
                Box(Modifier.semantics { testTagsAsResourceId = true }) { App(store, nav) }
            }
        }
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        offered(intent)
    }

    /** A tapped pairing line is shown, never used by itself: a page may hold such a link too. */
    private fun offered(intent: Intent?) {
        val line = intent?.takeIf { it.action == Intent.ACTION_VIEW }?.dataString ?: return
        if (app.store.paired) app.store.say("Already paired. To change laptop: Settings, Workstation.") else app.store.offered = line
    }

    override fun onStart() {
        super.onStart()
        app.nav.barStays = getSystemService(AccessibilityManager::class.java)?.isTouchExplorationEnabled == true
        app.store.resumed()
    }

    override fun onStop() {
        super.onStop()
        app.store.paused()
    }

    override fun onDestroy() {
        app.phone.leave(this)
        super.onDestroy()
    }
}

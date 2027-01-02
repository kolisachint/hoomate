package dev.hoomate.app

import android.annotation.SuppressLint
import android.app.AlertDialog
import android.content.Context
import android.view.ContextThemeWrapper
import android.view.MotionEvent
import android.webkit.CookieManager
import android.webkit.JsPromptResult
import android.webkit.JsResult
import android.webkit.PermissionRequest
import android.webkit.RenderProcessGoneDetail
import android.webkit.ServiceWorkerClient
import android.webkit.ServiceWorkerController
import android.webkit.WebChromeClient
import android.webkit.WebResourceRequest
import android.webkit.WebResourceResponse
import android.webkit.WebSettings
import android.webkit.WebView
import android.webkit.WebViewClient
import android.widget.EditText
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.AlertDialog as Ask
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.toArgb
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import dev.hoomate.core.PageFile
import dev.hoomate.core.PageRoute
import dev.hoomate.core.documentAsPage
import dev.hoomate.core.documentIsHtml
import dev.hoomate.core.documentName
import dev.hoomate.core.pageForPhone
import dev.hoomate.core.pageFromHttps
import dev.hoomate.core.pageHttpsHost
import dev.hoomate.core.pageHttpsPolicy
import dev.hoomate.core.pageRoute
import dev.hoomate.core.pageToHttps
import dev.hoomate.core.pageUrl
import dev.hoomate.core.readerPolicy
import java.io.ByteArrayInputStream
import java.util.concurrent.atomic.AtomicReference
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

// An HTML page as itself: its scripts run, and its pictures, styles and other pages come from its
// folder on the laptop, one by one. A document reads in the same view, as a page without scripts.
// Nothing comes from the network: every request is answered here, and the page's policy (core) stops
// what does not ask. Each channel's pages have an https name of their own, which leads nowhere, so
// what they remember stays apart.

@Composable
fun WebPage(channel: String, path: String, text: String, room: PaddingValues) =
    WebShow(channel, path, if (documentIsHtml(path)) pageForPhone(text) else null, scripts = true, room)

/** Markdown, a table or other words, as a page in the app's colours. */
@Composable
fun ReaderPage(channel: String, path: String, text: String, room: PaddingValues) {
    val dark = ink.dark
    // The last words end over the bar.
    val under = room.calculateBottomPadding().value.toInt()
    // A diagram takes a moment to draw.
    val page by produceState<String?>(null, path, text, dark) {
        value = withContext(Dispatchers.Default) { documentAsPage(path, text, dark).replaceFirst("</style>", "html{padding-bottom:${under}px}</style>") }
    }
    page?.let { WebShow(channel, path, it, scripts = false, room) }
}

/** `html`: the page itself, when it is here already. New words build the page again. */
@Composable
private fun WebShow(channel: String, path: String, html: String?, scripts: Boolean, room: PaddingValues) {
    val store = LocalStore.current
    val nav = LocalNav.current
    val colors = ink
    // A link to the outside, until the person says yes.
    var outside by remember { mutableStateOf<String?>(null) }
    // Goes up when Android stopped the page to save memory.
    var life by remember { mutableIntStateOf(0) }
    // A page that fills the screen and doesn't scroll ends over the bar.
    var short by remember { mutableStateOf(false) }
    key(channel, path, html, colors.dark, life) {
        val page = remember {
            Web(
                channel, path, html, scripts, store, nav,
                outside = { outside = it }, gone = { life += 1 }, short = { short = it },
            )
        }
        DisposableEffect(page) {
            nav.web = page
            onDispose { if (nav.web === page) nav.web = null }
        }
        Box(Modifier.fillMaxSize().padding(top = room.calculateTopPadding(), bottom = if (short) room.calculateBottomPadding() else 0.dp).tag("document.page")) {
            AndroidView(
                { page.view(it, colors.dark, colors.bg.toArgb()) }, Modifier.fillMaxSize(),
                onRelease = { page.end() },
            ) { page.room = room.calculateBottomPadding() }
        }
    }
    outside?.let { url ->
        Ask(
            { outside = null },
            {
                WordButton("Open", "outside.open") {
                    outside = null
                    store.sys.open(url)
                }
            },
            dismissButton = { WordButton("Cancel", "outside.cancel", color = colors.muted) { outside = null } },
            title = { Words("Open in the browser?", Type.head) }, text = { Words(url, Type.sub, colors.muted, lines = 4) }, containerColor = colors.card,
        )
    }
}

/** One page in its web view. */
private class Web(
    private val channel: String,
    private val path: String,
    html: String?,
    private val scripts: Boolean,
    private val store: Store,
    private val nav: Nav,
    private val outside: (String) -> Unit,
    private val gone: () -> Unit,
    private val short: (Boolean) -> Unit,
) : OpenPage {
    private val host = pageHttpsHost(channel)
    private val address = pageToHttps(pageUrl(path), host)
    private val policy = if (scripts) pageHttpsPolicy(host) else readerPolicy(host)

    /** The page itself is here before it is asked for the first time. A document always is. */
    private val first = AtomicReference(html?.toByteArray())
    private var view: WebView? = null
    var room: Dp = 0.dp

    @SuppressLint("SetJavaScriptEnabled", "ClickableViewAccessibility")
    fun view(context: Context, dark: Boolean, paper: Int): WebView {
        // The page hears the app's light or dark, which may not be the phone's.
        val look = if (dark) R.style.PageDark else R.style.PageLight
        val view = WebView(ContextThemeWrapper(context, look))
        this.view = view
        nothingElse()
        view.setBackgroundColor(if (scripts) android.graphics.Color.WHITE else paper)
        view.isVerticalScrollBarEnabled = true
        view.settings.apply {
            javaScriptEnabled = scripts
            domStorageEnabled = scripts
            allowFileAccess = false
            allowContentAccess = false
            setGeolocationEnabled(false)
            mixedContentMode = WebSettings.MIXED_CONTENT_NEVER_ALLOW
            cacheMode = WebSettings.LOAD_NO_CACHE
            builtInZoomControls = true
            displayZoomControls = false
            useWideViewPort = true
            loadWithOverviewMode = true
        }
        view.webViewClient = Client()
        view.webChromeClient = Asks()
        view.setDownloadListener { _, _, _, _, _ -> store.say("A page can't save files on the phone. Open it on the laptop for that.") }
        // The bar makes room as the page is read.
        var finger = false
        view.setOnTouchListener { _, event ->
            if (event.actionMasked == MotionEvent.ACTION_DOWN) finger = true
            false
        }
        val scale = context.resources.displayMetrics.density
        view.setOnScrollChangeListener { _, _, at, _, _ ->
            val length = view.contentHeight * view.scale / scale - view.height / scale
            nav.scrolled(at / scale, length.coerceAtLeast(0f), feed = false, finger = finger)
        }
        view.loadUrl(address)
        return view
    }

    fun end() {
        view?.stopLoading()
        view?.destroy()
        view = null
    }

    override fun back(): Boolean {
        val view = view ?: return false
        if (!view.canGoBack() || view.url?.substringBefore('#') == address) return false
        view.goBack()
        return true
    }

    override fun reload() {
        view?.reload()
    }

    private inner class Client : WebViewClient() {
        // On a thread of the web view's own: this waits for the laptop.
        override fun shouldInterceptRequest(view: WebView, request: WebResourceRequest): WebResourceResponse? {
            // A picture written into the page is there already.
            if (request.url.scheme == "data") return null
            val url = request.url.toString()
            if (request.method != "GET" || request.url.host != host) return refused()
            val asked = url.substringBefore('#')
            val file = if (asked == address && (!scripts || first.get() != null)) {
                (if (scripts) first.getAndSet(null) else first.get())?.let { PageFile("text/html; charset=utf-8", it) }
            } else {
                store.pageFile(channel, path, pageFromHttps(asked, host))
            }
            return answer(request, file)
        }

        override fun shouldOverrideUrlLoading(view: WebView, request: WebResourceRequest): Boolean {
            val url = pageFromHttps(request.url.toString(), host)
            when (val route = pageRoute(url, path, request.hasGesture() && request.isForMainFrame)) {
                PageRoute.Stay -> return false
                is PageRoute.Open -> nav.openFile(route.path, channel, store)
                PageRoute.Ask -> outside(url)
                PageRoute.Stop -> {}
            }
            return true
        }

        override fun onPageFinished(view: WebView, url: String) {
            // The last words of a web page end over the bar too: it gets room there, if it scrolls at all.
            if (!scripts) return
            val room = room.value.toInt()
            view.postDelayed({
                if (view !== this@Web.view) return@postDelayed
                val scrolls = view.canScrollVertically(1) || view.canScrollVertically(-1)
                short(!scrolls)
                if (scrolls) view.evaluateJavascript("document.documentElement.style.paddingBottom='${room}px'", null)
            }, 120)
        }

        override fun onRenderProcessGone(view: WebView, detail: RenderProcessGoneDetail): Boolean {
            gone()
            return true
        }
    }

    private fun refused() = WebResourceResponse("text/plain", "utf-8", 403, "Forbidden", emptyMap(), ByteArrayInputStream(ByteArray(0)))

    private fun answer(request: WebResourceRequest, file: PageFile?): WebResourceResponse {
        val headers = mutableMapOf("Content-Security-Policy" to policy, "Cache-Control" to "no-store", "Accept-Ranges" to "bytes")
        if (file == null) {
            val words = if (request.isForMainFrame) {
                pageForPhone("<p style=\"font:16px system-ui;margin:2rem\">This page didn't come from your laptop. Go back, or reload it once the laptop is on.</p>")
            } else ""
            return WebResourceResponse("text/html", "utf-8", 404, "Not Found", headers, ByteArrayInputStream(words.toByteArray()))
        }
        val kind = file.kind.substringBefore(';').trim()
        val letters = file.kind.substringAfter("charset=", "").ifEmpty { null }
        // Sound and video ask for a part at a time.
        val asked = request.requestHeaders.entries.firstOrNull { it.key.equals("Range", true) }?.value
        val part = part(asked, file.data.size) ?: return WebResourceResponse(kind, letters, 200, "OK", headers, ByteArrayInputStream(file.data))
        headers["Content-Range"] = "bytes ${part.first}-${part.last}/${file.data.size}"
        headers["Content-Length"] = "${part.last - part.first + 1}"
        return WebResourceResponse(
            kind, letters, 206, "Partial Content", headers, ByteArrayInputStream(file.data, part.first, part.last - part.first + 1),
        )
    }

    /** `alert`, `confirm` and `prompt`, under the file's name. */
    private inner class Asks : WebChromeClient() {
        private fun ask(view: WebView, words: String, result: JsResult, field: EditText? = null, cancel: Boolean = true): Boolean {
            val ask = AlertDialog.Builder(view.context).setTitle(documentName(path)).setMessage(words)
                .setPositiveButton("OK") { _, _ -> if (result is JsPromptResult) result.confirm(field?.text?.toString().orEmpty()) else result.confirm() }
                .setOnCancelListener { result.cancel() }
            if (field != null) ask.setView(field)
            if (cancel) ask.setNegativeButton("Cancel") { _, _ -> result.cancel() }
            ask.show()
            return true
        }

        override fun onJsAlert(view: WebView, url: String, message: String, result: JsResult) = ask(view, message, result, cancel = false)
        override fun onJsConfirm(view: WebView, url: String, message: String, result: JsResult) = ask(view, message, result)
        override fun onJsPrompt(view: WebView, url: String, message: String, defaultValue: String?, result: JsPromptResult) =
            ask(view, message, result, EditText(view.context).apply { setText(defaultValue.orEmpty()) })

        override fun onPermissionRequest(request: PermissionRequest) = request.deny()
    }
}

/** The bytes that `Range: bytes=from-to` asks for; null for the whole file. */
internal fun part(range: String?, count: Int): IntRange? {
    if (range == null || !range.startsWith("bytes=") || count <= 0) return null
    val ends = range.removePrefix("bytes=").split("-")
    if (ends.size != 2) return null
    // "-500": the last 500 bytes.
    val from = ends[0].toIntOrNull() ?: return ends[1].toIntOrNull()?.takeIf { it > 0 }?.let { maxOf(0, count - it)..<count }
    val to = minOf(ends[1].toIntOrNull() ?: (count - 1), count - 1)
    return if (from <= to) from..to else null
}

private var closed = false

/** No page keeps cookies, and no worker of a page reaches the network behind the app's back. */
private fun nothingElse() {
    if (closed) return
    closed = true
    CookieManager.getInstance().setAcceptCookie(false)
    ServiceWorkerController.getInstance().apply {
        setServiceWorkerClient(object : ServiceWorkerClient() {
            override fun shouldInterceptRequest(request: WebResourceRequest) =
                WebResourceResponse("text/plain", "utf-8", 403, "Forbidden", emptyMap(), ByteArrayInputStream(ByteArray(0)))
        })
        serviceWorkerWebSettings.allowContentAccess = false
        serviceWorkerWebSettings.allowFileAccess = false
        serviceWorkerWebSettings.blockNetworkLoads = true
    }
}

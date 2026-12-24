import CryptoKit
import HoomateCore
import InkunoMarkdown
import SwiftUI
import UIKit
import WebKit

// An HTML page as itself, like Inkuno's: its scripts run, and its pictures, styles and other pages
// come from its folder on the laptop, one by one. Nothing comes from the network: the page's policy
// says so (core), and Inkuno's content rules stop what a policy can't.

struct WebPage: View {
    @Environment(Store.self) private var store
    @Environment(Nav.self) private var nav
    let channelId: String
    let path: String
    /// The page's words, which are here already.
    let text: String
    @State private var rules: WKContentRuleList?
    @State private var files: PageFiles?
    @State private var unsafe = false
    /// A link to the outside, until the person says yes.
    @State private var outside: URL?

    var body: some View {
        Group {
            if let rules, let files {
                WebPageView(
                    files: files, rules: rules, nav: nav,
                    open: { nav.openFile($0, channel: channelId, store: store) }, ask: { outside = $0 },
                    cantSave: { store.say("A page can't save files on the iPhone. Open it on the laptop for that.") })
                    .id(ObjectIdentifier(files))
            } else if unsafe {
                QuietLine("\(documentName(path: path)) can't be opened safely right now.")
                    .padding(16)
                    .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
            } else {
                Color.clear
            }
        }
        // New words build the page again.
        .task(id: text) {
            files = store.pageFiles(channel: channelId, page: path, text: text)
            guard rules == nil else { return }
            rules = await PageContentRules.compiled()
            unsafe = rules == nil
        }
        .alert(
            "Open in the browser?",
            isPresented: Binding(get: { outside != nil }, set: { if !$0 { outside = nil } }),
            presenting: outside
        ) { url in
            Button("Cancel", role: .cancel) {}
            Button("Open") { UIApplication.shared.open(url) }
        } message: { url in
            Text(url.absoluteString)
        }
    }
}

private struct WebPageView: UIViewRepresentable {
    let files: PageFiles
    let rules: WKContentRuleList
    let nav: Nav
    let open: (String) -> Void
    let ask: (URL) -> Void
    let cantSave: () -> Void

    func makeCoordinator() -> Coordinator { Coordinator(self) }

    func makeUIView(context: Context) -> WKWebView {
        let configuration = WKWebViewConfiguration()
        configuration.userContentController.add(rules)
        configuration.setURLSchemeHandler(files, forURLScheme: pageScheme())
        configuration.websiteDataStore = files.memory
        configuration.allowsInlineMediaPlayback = true
        let view = WKWebView(frame: .zero, configuration: configuration)
        view.navigationDelegate = context.coordinator
        view.uiDelegate = context.coordinator
        context.coordinator.watch.follow(view.scrollView, nav: nav)
        if let url = files.address { view.load(URLRequest(url: url)) }
        nav.web = OpenWebPage(view: view, address: files.address)
        return view
    }

    func updateUIView(_ view: WKWebView, context: Context) {
        context.coordinator.parent = self
    }

    static func dismantleUIView(_ view: WKWebView, coordinator: Coordinator) {
        coordinator.watch.stop()
        view.stopLoading()
    }

    @MainActor
    final class Coordinator: NSObject, WKNavigationDelegate, WKUIDelegate {
        var parent: WebPageView
        let watch = ScrollWatch()

        init(_ parent: WebPageView) { self.parent = parent }

        func webView(
            _ webView: WKWebView, decidePolicyFor action: WKNavigationAction
        ) async -> WKNavigationActionPolicy {
            guard let url = action.request.url else { return .cancel }
            if action.shouldPerformDownload {
                parent.cantSave()
                return .cancel
            }
            // A link to a new window has no frame yet.
            let tapped = action.navigationType == .linkActivated
                && (action.targetFrame?.isMainFrame ?? true)
            switch pageRoute(url: url.absoluteString, page: parent.files.page, tapped: tapped) {
            case .stay:
                if action.targetFrame != nil { return .allow }
                // There is one window: the page opens in it.
                webView.load(action.request)
            case .open(let path): parent.open(path)
            case .ask: parent.ask(url)
            case .stop: break
            }
            return .cancel
        }

        /// iOS stopped the page to save memory.
        func webViewWebContentProcessDidTerminate(_ webView: WKWebView) { webView.reload() }

        // `alert`, `confirm` and `prompt`: without these the page would hear Cancel at once.

        func webView(
            _ webView: WKWebView, runJavaScriptAlertPanelWithMessage message: String,
            initiatedByFrame frame: WKFrameInfo
        ) async {
            _ = await asked(message, over: webView, cancel: false)
        }

        func webView(
            _ webView: WKWebView, runJavaScriptConfirmPanelWithMessage message: String,
            initiatedByFrame frame: WKFrameInfo
        ) async -> Bool {
            await asked(message, over: webView) != nil
        }

        func webView(
            _ webView: WKWebView, runJavaScriptTextInputPanelWithPrompt prompt: String,
            defaultText: String?, initiatedByFrame frame: WKFrameInfo
        ) async -> String? {
            await asked(prompt, over: webView, words: defaultText ?? "")
        }

        /// The page's question. Nil for Cancel, else the words, which are empty without a field.
        private func asked(
            _ message: String, over webView: WKWebView, cancel: Bool = true, words: String? = nil
        ) async -> String? {
            var top = webView.window?.rootViewController
            while let next = top?.presentedViewController, !next.isBeingDismissed { top = next }
            guard let top, top.presentedViewController == nil else { return nil }
            return await withCheckedContinuation { answer in
                let name = documentName(path: parent.files.page)
                let panel = UIAlertController(title: name, message: message, preferredStyle: .alert)
                if let words { panel.addTextField { $0.text = words } }
                if cancel {
                    panel.addAction(UIAlertAction(title: "Cancel", style: .cancel) { _ in
                        answer.resume(returning: nil)
                    })
                }
                panel.addAction(UIAlertAction(title: "OK", style: .default) { [weak panel] _ in
                    answer.resume(returning: panel?.textFields?.first?.text ?? "")
                })
                top.present(panel, animated: true)
            }
        }
    }
}

/// The web page on the screen, for the bar: Back and Reload.
@MainActor
struct OpenWebPage {
    weak var view: WKWebView?
    let address: URL?

    /// Goes back to the page it came from. False on the page that was opened first.
    func back() -> Bool {
        guard let view, view.window != nil, view.canGoBack, view.url?.path != address?.path else { return false }
        view.goBack()
        return true
    }

    func reload() { view?.reload() }
}

/// Gives a page its files, from the laptop.
@MainActor
final class PageFiles: NSObject, WKURLSchemeHandler {
    let page: String
    let address: URL?
    /// What the channel's pages remember between visits (`localStorage`), apart from other channels'.
    let memory: WKWebsiteDataStore
    private let client: HoomateClient
    private let channel: String
    /// An HTML page itself is here before it is asked for the first time.
    private var first: Data?
    /// The requests that wait, each with a number: a new one can stand where a stopped one stood.
    private var tasks: [Int: any WKURLSchemeTask] = [:]
    private var last = 0
    /// A request waits for its answer on a thread of its own.
    private let queue: OperationQueue = {
        let queue = OperationQueue()
        queue.maxConcurrentOperationCount = 6
        queue.qualityOfService = .userInitiated
        return queue
    }()

    init(client: HoomateClient, channel: String, page: String, text: String) {
        self.client = client
        self.channel = channel
        self.page = page
        address = URL(string: pageUrl(path: page))
        first = documentIsHtml(path: page) ? Data(pageForPhone(html: text).utf8) : nil
        memory = WKWebsiteDataStore(forIdentifier: PageFiles.memoryId(channel))
    }

    private static func memoryId(_ channel: String) -> UUID {
        SHA256.hash(data: Data(channel.utf8)).withUnsafeBytes { bytes in
            NSUUID(uuidBytes: bytes.bindMemory(to: UInt8.self).baseAddress) as UUID
        }
    }

    /// Forgets what every channel's pages remember.
    static func forgetAll() {
        WKWebsiteDataStore.fetchAllDataStoreIdentifiers { ids in
            for id in ids { WKWebsiteDataStore.remove(forIdentifier: id) { _ in } }
        }
    }

    func webView(_ webView: WKWebView, start task: any WKURLSchemeTask) {
        guard let url = task.request.url else { return }
        last += 1
        let id = last
        tasks[id] = task
        if let first, url == address {
            self.first = nil
            answer(id, url, PageFile(kind: "text/html; charset=utf-8", data: first))
            return
        }
        let (client, channel, page) = (client, channel, page)
        queue.addOperation { [weak self] in
            let file = client.pageFile(channelId: channel, page: page, url: url.absoluteString)
            DispatchQueue.main.async { [weak self] in self?.answer(id, url, file) }
        }
    }

    func webView(_ webView: WKWebView, stop task: any WKURLSchemeTask) {
        tasks = tasks.filter { $0.value !== task }
    }

    /// Answers a request that still waits. A task that was stopped may not be touched.
    private func answer(_ id: Int, _ url: URL, _ file: PageFile?) {
        guard let task = tasks.removeValue(forKey: id) else { return }
        var status = 200
        var data = file?.data ?? Data()
        var headers = [
            "Content-Type": file?.kind ?? "text/html; charset=utf-8",
            "Content-Security-Policy": pagePolicy(),
            "Cache-Control": "no-store",
            "Accept-Ranges": "bytes",
        ]
        if file == nil {
            status = 404
            if task.request.mainDocumentURL == url {
                data = Data(pageForPhone(html: "<p style=\"font:-apple-system-body;margin:2rem\">This page didn't come from your laptop. Go back, or reload it once the laptop is on.</p>").utf8)
            }
        } else if let part = Self.part(task.request.value(forHTTPHeaderField: "Range"), of: data.count) {
            // Sound and video ask for a part at a time.
            headers["Content-Range"] = "bytes \(part.lowerBound)-\(part.upperBound - 1)/\(data.count)"
            data = data.subdata(in: part)
            status = 206
        }
        headers["Content-Length"] = "\(data.count)"
        guard let response = HTTPURLResponse(
            url: url, statusCode: status, httpVersion: "HTTP/1.1", headerFields: headers)
        else { return task.didFailWithError(URLError(.badServerResponse)) }
        task.didReceive(response)
        task.didReceive(data)
        task.didFinish()
    }

    /// The bytes that `Range: bytes=from-to` asks for; nil for the whole file.
    private static func part(_ range: String?, of count: Int) -> Range<Int>? {
        guard let range, range.hasPrefix("bytes="), count > 0 else { return nil }
        let ends = range.dropFirst(6).split(separator: "-", omittingEmptySubsequences: false)
        guard ends.count == 2 else { return nil }
        guard let from = Int(ends[0]) else {
            // "-500": the last 500 bytes.
            guard let last = Int(ends[1]), last > 0 else { return nil }
            return max(0, count - last)..<count
        }
        let to = min(Int(ends[1]) ?? count - 1, count - 1)
        return from <= to ? from..<(to + 1) : nil
    }
}

import Foundation
import HoomateCore
import InkunoMarkdown
import Observation
import SwiftUI
import UIKit

/// The app's one connection to the host, and the reads the screens draw from.
///
/// Everything here goes through the shared Rust core (`HoomateCore`): the connection, the
/// workspace and what each page says are the same code the desktop app runs. Swift only draws.
@MainActor
@Observable
final class Store {
    private(set) var conn: ConnState = .connecting
    private(set) var paired = false
    /// Bumped on every change from the host, and twice a minute for the times ("5m"). Every read
    /// below touches it, so a view that read anything draws again.
    private(set) var revision = 0
    /// What was just done or refused, at the top for a moment, some with Undo.
    private(set) var notices: [Notice] = []
    /// A channel that was just made: the root opens it.
    var made: String?
    /// What is typed in each box, by its place: a channel's or chat's id, "new", "task:…".
    var drafts: [String: String] = [:]

    /// Appearance › "Use emoji for states": kept on this phone only.
    var useEmoji: Bool = UserDefaults.standard.object(forKey: "useEmoji") as? Bool ?? true {
        didSet { UserDefaults.standard.set(useEmoji, forKey: "useEmoji") }
    }

    /// Appearance › Theme: "System", "Light" or "Dark", kept on this phone only.
    var theme: String = UserDefaults.standard.string(forKey: "theme") ?? "System" {
        didSet { UserDefaults.standard.set(theme, forKey: "theme") }
    }

    /// Notifications › "Morning line in Home": the hour it starts showing (7, 8 or 9), or -1 for
    /// Off. Kept on this phone only; 08:00 by default.
    var morningHour: Int = UserDefaults.standard.object(forKey: "morningHour") as? Int ?? 8 {
        didSet { UserDefaults.standard.set(morningHour, forKey: "morningHour") }
    }

    /// The colour scheme to draw in: the UI walk's forced one, else the phone's Theme setting.
    var scheme: ColorScheme? {
        if let forced = Store.forcedScheme { return forced }
        switch theme {
        case "Light": return .light
        case "Dark": return .dark
        default: return nil
        }
    }

    /// Each channel's AGENTS.md as the host last sent it, by channel id.
    private(set) var instructions: [String: Instructions] = [:]

    /// The document open in the viewer, and where its text stands.
    private(set) var document: OpenedDocument?

    private var client: HoomateClient?
    @ObservationIgnored private var clock: Timer?

    /// `HOOMATE_THEME=light|dark` forces the appearance (the UI walk shoots both).
    static var forcedScheme: ColorScheme? {
        switch ProcessInfo.processInfo.environment["HOOMATE_THEME"] {
        case "dark": .dark
        case "light": .light
        default: nil
        }
    }

    init() {
        // `HOOMATE_PAIRING` comes from the UI walk; a person pairs on the pairing screen.
        if let line = ProcessInfo.processInfo.environment["HOOMATE_PAIRING"] ?? Keychain.read() {
            connect(line)
        }
        clock = Timer.scheduledTimer(withTimeInterval: 30, repeats: true) { [weak self] _ in
            Task { @MainActor in self?.revision &+= 1 }
        }
    }

    // MARK: Pairing

    /// Pairs with the host the line names. Returns the problem in words, or nil.
    func pair(_ line: String) -> String? {
        do {
            let clean = try checkPairing(line: line.trimmingCharacters(in: .whitespacesAndNewlines))
            Keychain.save(clean)
            connect(clean)
            return nil
        } catch {
            return Store.describe(error)
        }
    }

    func unpair() {
        client?.forgetLaptop()
        client = nil
        Keychain.delete()
        PageFiles.forgetAll()
        paired = false
        conn = .connecting
        revision &+= 1
    }

    private func connect(_ line: String) {
        client?.disconnect()
        let device = UIDevice.current
        let name = "hoomate-ios \(Store.version) (\(device.systemName) \(device.systemVersion))"
        do {
            let client = try HoomateClient(
                pairingLine: line, clientName: name, zone: TimeZone.current.identifier,
                folder: Store.keptFolder(), listener: Bridge(store: self))
            self.client = client
            paired = true
            conn = client.state()
        } catch {
            say(Store.describe(error))
            paired = false
        }
    }

    fileprivate func heard(_ event: Heard) {
        switch event {
        case .state(let state): conn = state
        case .changed:
            if let id = client?.madeChannel() { made = id }
        case .refused(let reason): say(reason)
        case .instructions(let channel, let path, let text):
            instructions[channel] = Instructions(path: path, text: text)
        case .document(let channel, let path, let text, let picture):
            if document?.channel == channel, document?.path == path {
                document?.state = picture.isEmpty ? .ready(text) : .picture(picture)
            }
        case .documentRefused(let channel, let path, let reason):
            if document?.channel == channel, document?.path == path {
                document?.state = .refused(reason)
            }
        }
        revision &+= 1
    }

    // MARK: Notices

    /// Shows a line at the top for a moment.
    func say(_ text: String, undo: UInt64? = nil) {
        guard !text.isEmpty else { return }
        let notice = Notice(text: text, undo: undo)
        notices.removeAll { $0.text == text }
        notices.append(notice)
        if notices.count > 3 { notices.removeFirst() }
        Task { @MainActor [weak self] in
            try? await Task.sleep(for: .seconds(undo == nil ? 4 : 9))
            self?.notices.removeAll { $0.id == notice.id }
        }
    }

    func undo(_ notice: Notice) {
        notices.removeAll { $0.id == notice.id }
        if let number = notice.undo { run { try $0.undo(number: number) } }
    }

    // MARK: Reads

    /// Reads from the shared core, and draws again when anything changes.
    func read<T>(_ otherwise: T, _ body: (HoomateClient) -> T) -> T {
        _ = revision
        guard let client else { return otherwise }
        return body(client)
    }

    var offline: Bool {
        if case .connected = conn { return false }
        return true
    }

    var hostName: String { read("") { $0.hostName() } }

    var hostVersions: HostVersions {
        read(HostVersions(host: "", hoocode: "")) { $0.hostVersions() }
    }

    /// How the laptop, hoocode and the agents are, a line each.
    var health: [HealthRow] { read([]) { $0.health() } }

    /// What the phone itself needs, then what the laptop does.
    var needs: [NeedRow] { read([]) { $0.needs() } }

    /// Why no agent can work although the laptop answers.
    var laptopTrouble: String? { read(nil) { $0.laptopTrouble() } }

    /// Home, top down; nil before the app is paired.
    var home: HomePage? {
        read(nil) { $0.home(morningFrom: morningHour < 0 ? nil : UInt8(clamping: morningHour)) }
    }

    var now: NowPage? { read(nil) { $0.nowPage() } }
    var waits: Int { read(0) { Int($0.waits()) } }
    var hasNewArtefacts: Bool { read(false) { $0.hasNewArtefacts() } }
    var groups: [GroupRow] { read([]) { $0.groups() } }

    func channel(_ id: String) -> ChannelInfo? { read(nil) { $0.channel(channelId: id) } }
    func artefact(_ id: String) -> ArtefactInfo? { read(nil) { $0.artefact(artefactId: id) } }
    func task(_ id: String) -> TaskPage? { read(nil) { $0.taskPage(taskId: id) } }
    func menu(_ node: MenuNode) -> [MenuLine] { read([]) { $0.menu(node: node) } }
    func name(_ node: MenuNode) -> String { read("") { $0.nameOf(node: node) } }

    // MARK: What the person does (false: not sent, and a notice says why)

    /// Sends one request.
    @discardableResult
    func run(_ action: (HoomateClient) throws -> Void) -> Bool {
        guard let client else {
            say("Not paired with a laptop.")
            return false
        }
        do {
            try action(client)
            return true
        } catch {
            say(Store.describe(error))
            return false
        }
    }

    /// Sends one request and shows what it did, with Undo where there is one.
    @discardableResult
    func tell(_ action: (HoomateClient) throws -> Said) -> Bool {
        run { client in
            if offline {
                throw HoomateError.Send(reason: offlineLine())
            }
            let said = try action(client)
            say(said.text, undo: said.undo)
        }
    }

    /// Starts a chat and gives its id.
    func startChat(_ text: String, files: [FileToSend] = []) -> String? {
        var id: String?
        run { id = try $0.startChat(text: text, files: files) }
        return id
    }

    /// Answers a question, or resumes, starts again or drops what stopped.
    func answer(_ turn: Turn, _ choice: AnswerChoice) {
        run { try $0.answer(turn: turn, optionId: choice.id) }
    }

    /// The person leaves a page: its new results were seen.
    func left(_ page: Page) {
        if let thing = page.thing { _ = try? client?.seenOn(page: thing) }
    }

    func opened(_ page: Page) {
        if let thing = page.thing { client?.opened(thing: thing) }
    }

    // MARK: Settings

    var hostSettings: HostSettings? {
        _ = revision
        return client?.hostSettings()
    }

    @discardableResult
    func save(_ settings: HostSettings) -> Bool {
        run { try $0.setHostSettings(settings: settings) }
    }

    var modelChoices: [Choice] {
        _ = revision
        return client?.modelChoices() ?? []
    }

    func modelLabel(_ model: String?) -> String {
        _ = revision
        return client?.modelLabel(model: model) ?? "Host default"
    }

    func effortChoices(_ model: String?) -> [Choice] {
        _ = revision
        return client?.effortChoices(model: model) ?? []
    }

    var groupEdits: [GroupEdit] {
        _ = revision
        return client?.groupEdits() ?? []
    }

    func channelEdit(_ id: String) -> ChannelEdit? {
        _ = revision
        return client?.channelEdit(channelId: id)
    }

    var archivedChannels: [ChannelEdit] {
        _ = revision
        return client?.archivedChannels() ?? []
    }

    @discardableResult
    func save(_ channel: ChannelEdit) -> Bool {
        run { try $0.editChannel(edit: channel) }
    }

    @discardableResult
    func save(_ group: GroupEdit) -> Bool {
        run { try $0.editGroup(edit: group) }
    }

    /// Asks the host for the channel's AGENTS.md; it lands in `instructions`.
    func readInstructions(_ channel: String) {
        _ = run { try $0.readInstructions(channelId: channel) }
    }

    @discardableResult
    func writeInstructions(_ channel: String, text: String) -> Bool {
        run { try $0.writeInstructions(channelId: channel, text: text) }
    }

    /// Opens a document of a channel's folder in the viewer: asks the host for its text. A video plays
    /// from the phone's copy, which may have to come first.
    func openDocument(channel: String, path: String, artefact: String?) {
        document = OpenedDocument(channel: channel, path: path, state: .loading)
        guard let client else { return }
        if documentIsVideo(path: path), let artefact {
            Task {
                let state: OpenedDocument.State
                do {
                    state = .video(try await file(of: artefact))
                } catch {
                    state = .refused(Store.describe(error))
                }
                if document?.channel == channel, document?.path == path { document?.state = state }
            }
            return
        }
        do {
            try client.openDocument(channelId: channel, path: path)
        } catch {
            document?.state = .refused(Store.describe(error))
        }
    }

    /// An artefact as a file of this phone. It is there without the laptop once it was copied.
    private func file(of artefact: String) async throws -> URL {
        guard let client else { throw HoomateError.Send(reason: offlineLine()) }
        // It waits for the laptop, so not on this thread.
        let path = try await Task.detached { try client.artefactFile(artefactId: artefact) }.value
        return URL(fileURLWithPath: path)
    }

    /// Where an artefact goes: the Files app, or the share sheet.
    enum Taking { case files, share }

    /// Saves or shares an artefact.
    func take(_ artefact: String, to place: Taking) {
        Task {
            do {
                let file = try await file(of: artefact)
                let sheet: UIViewController = switch place {
                case .files: UIDocumentPickerViewController(forExporting: [file], asCopy: true)
                case .share: UIActivityViewController(activityItems: [file], applicationActivities: nil)
                }
                Store.present(sheet)
            } catch {
                say(Store.describe(error))
            }
        }
    }

    private static func present(_ sheet: UIViewController) {
        let scenes = UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }
        var top = scenes.flatMap(\.windows).first(where: \.isKeyWindow)?.rootViewController
        while let next = top?.presentedViewController, !next.isBeingDismissed { top = next }
        top?.present(sheet, animated: true)
    }

    /// What the phone keeps for when the laptop is away: out of the backups, since the laptop has it.
    private static func keptFolder() -> String? {
        guard var folder = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask)
            .first?.appending(path: "kept")
        else { return nil }
        try? FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        var values = URLResourceValues()
        values.isExcludedFromBackup = true
        try? folder.setResourceValues(values)
        return folder.path
    }

    func closeDocument() {
        document = nil
    }

    /// What an HTML page gets its files with.
    func pageFiles(channel: String, page: String, text: String) -> PageFiles? {
        client.map { PageFiles(client: $0, channel: channel, page: page, text: text) }
    }

    /// The pictures that a Markdown document names come from its folder on the laptop.
    func lendPictures(to reader: MarkdownReaderController, channel: String, page: String) {
        guard let client else { return }
        // Inkuno's reader looks for them on a disk: this folder stands for the laptop's.
        let laptop = URL(fileURLWithPath: "/laptop")
        reader.root = laptop
        reader.noteDirectory = laptop.appending(path: page).deletingLastPathComponent()
        reader.imageCache.reset()
        reader.imageCache.load = { request in
            let path = String(request.url.path.dropFirst(laptop.path.count + 1))
            guard let file = client.pageFile(channelId: channel, page: page, url: pageUrl(path: path))
            else { return nil }
            let copy = FileManager.default.temporaryDirectory.appending(path: UUID().uuidString)
            defer { try? FileManager.default.removeItem(at: copy) }
            guard (try? file.data.write(to: copy)) != nil else { return nil }
            return ImageCache.decode(ImageCache.Request(url: copy, maxPixel: request.maxPixel))
        }
    }

    // MARK: Helpers

    static func describe(_ error: Error) -> String {
        if let error = error as? HoomateError {
            switch error {
            case .Pairing(let reason), .Send(let reason), .Refused(let reason): return reason
            }
        }
        return error.localizedDescription
    }

    static var version: String {
        Bundle.main.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String ?? "0"
    }
}

/// A line at the top for a moment.
struct Notice: Identifiable, Equatable {
    let id = UUID()
    let text: String
    let undo: UInt64?
}

/// What the client heard, carried to the main actor.
enum Heard: Sendable {
    case state(ConnState)
    case changed
    case refused(String)
    case instructions(channel: String, path: String, text: String)
    case document(channel: String, path: String, text: String, picture: Data)
    case documentRefused(channel: String, path: String, reason: String)
}

/// A channel's AGENTS.md: where it is and what it says.
struct Instructions: Equatable {
    let path: String
    let text: String
}

/// A document open in the viewer (a result file in a channel's folder).
struct OpenedDocument: Equatable {
    enum State: Equatable {
        case loading
        case ready(String)
        /// A picture's bytes (a photo the person sent, say).
        case picture(Data)
        /// A video's file on this phone.
        case video(URL)
        case refused(String)
    }

    let channel: String
    /// Relative to the channel folder.
    let path: String
    var state: State

    func isFile(_ info: ArtefactInfo?) -> Bool { channel == info?.channelId && path == info?.path }

    var text: String? {
        if case .ready(let text) = state { return text }
        return nil
    }

    var name: String { documentName(path: path) }
}

/// The core's listener. It is called on the client's own thread, so it hops to the main actor.
final class Bridge: ClientListener, @unchecked Sendable {
    private weak var store: Store?

    init(store: Store) {
        self.store = store
    }

    func onState(state: ConnState) { send(.state(state)) }
    func onChanged() { send(.changed) }
    func onRefused(reason: String) { send(.refused(reason)) }
    func onInstructions(channelId: String, path: String, text: String) {
        send(.instructions(channel: channelId, path: path, text: text))
    }
    func onDocument(channelId: String, path: String, text: String, picture: Data) {
        send(.document(channel: channelId, path: path, text: text, picture: picture))
    }
    func onDocumentRefused(channelId: String, path: String, reason: String) {
        send(.documentRefused(channel: channelId, path: path, reason: reason))
    }

    private func send(_ event: Heard) {
        Task { @MainActor [weak self] in
            self?.store?.heard(event)
        }
    }
}

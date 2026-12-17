import Foundation
import HoomateCore
import Observation
import SwiftUI
import UIKit

/// The app's one connection to the host, and the reads the screens draw from.
///
/// Everything here goes through the shared Rust core (`HoomateCore`): the connection, the
/// workspace and the tree rows are the same code the desktop app runs. Swift only draws.
@MainActor
@Observable
final class Store {
    private(set) var conn: ConnState = .connecting
    private(set) var paired = false
    /// Bumped on every change from the host. Every read below touches it, so a view that read
    /// anything redraws when the host changes something.
    private(set) var revision = 0
    /// A line to show once, such as a refused request.
    var notice: String?
    /// The search palette is open.
    var searching = false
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
        client?.disconnect()
        client = nil
        Keychain.delete()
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
                pairingLine: line, clientName: name, listener: Bridge(store: self))
            self.client = client
            paired = true
            conn = client.state()
        } catch {
            notice = Store.describe(error)
            paired = false
        }
    }

    fileprivate func heard(_ event: Heard) {
        switch event {
        case .state(let state): conn = state
        case .changed: break
        case .refused(let reason): notice = reason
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

    // MARK: Reads

    var hostName: String {
        _ = revision
        return client?.hostName() ?? ""
    }

    /// "host 0.2.4 · hoocode 1.0.14", or "This laptop" before the host says.
    var workstationDetail: String {
        _ = revision
        return client?.workstationDetail() ?? ""
    }

    /// The lines at the top of a task's view, worked out in the core.
    func taskHead(_ id: String) -> TaskHeadInfo? {
        _ = revision
        return client?.taskHead(taskId: id, nowMs: Store.nowMs)
    }

    var hostVersions: HostVersions {
        _ = revision
        return client?.hostVersions() ?? HostVersions(host: "", hoocode: "")
    }

    var needsYou: Int {
        _ = revision
        return Int(client?.needsYou() ?? 0)
    }

    var channels: [ChannelInfo] {
        _ = revision
        return client?.channels() ?? []
    }

    /// The workspace list: each group with its channels and their count lines.
    var groups: [WorkspaceGroup] {
        _ = revision
        return client?.workspaceGroups(emoji: useEmoji) ?? []
    }

    /// The line under the 🏠 Home row.
    var homeLine: String {
        _ = revision
        return client?.homeLine() ?? ""
    }

    /// Home's morning line ("Good morning. 2 need you, …"), from the chosen hour until noon on
    /// this phone's clock; nil when it does not show now.
    var morningLine: String? {
        _ = revision
        let hour = Calendar.current.component(.hour, from: Date())
        let chosen: UInt8? = morningHour < 0 ? nil : UInt8(clamping: morningHour)
        return client?.morningLine(chosenHour: chosen, hour: UInt8(clamping: hour))
    }

    var home: ChannelInfo? {
        channels.first { $0.home }
    }

    /// The "📎 Files" row, as the sidebar rows of the shared core give it.
    var filesRow: SidebarRow? {
        _ = revision
        return client?.sidebarRows(folded: [], showClosed: [], hideTasks: true)
            .first { $0.rowType == .files }
    }

    /// Every file sent and made, newest first (the Files screen).
    var files: [FileInfo] {
        _ = revision
        return client?.files() ?? []
    }

    /// The 📎 Files row's count line: "4 files · what you sent and what the agents made".
    var filesLine: String {
        _ = revision
        return client?.filesLine() ?? ""
    }

    /// Every ask that waits on the person, from every channel, oldest first.
    var needsYouFeed: [FeedEntry] {
        _ = revision
        return client?.needsYouFeed() ?? []
    }

    /// Home's feed: its own messages, with every channel's asks and results.
    var homeFeed: [FeedEntry] {
        _ = revision
        return client?.homeFeed() ?? []
    }

    /// The channel's live tasks, for the Active tray.
    func active(_ channelId: String) -> [TaskInfo] {
        _ = revision
        return client?.active(channelId: channelId) ?? []
    }

    /// The channel agent's own question, if it waits on one.
    func channelAsk(_ channelId: String) -> AskInfo? {
        _ = revision
        return client?.channelAsk(channelId: channelId)
    }

    /// A task's conversation, with activity runs folded.
    func taskThread(_ taskId: String) -> [ThreadBlock] {
        _ = revision
        return client?.taskThread(taskId: taskId) ?? []
    }

    /// The commands the iPhone palette offers, besides opening channels and tasks.
    static let paletteCommands = [
        PaletteCommand(id: "all-channels", title: "All channels"),
        PaletteCommand(id: "settings", title: "Settings"),
    ]

    /// The palette's rows for what is typed: the same ranking as the desktop's Cmd+K.
    func palette(_ query: String) -> [PaletteItem] {
        _ = revision
        return client?.palette(query: query, commands: Store.paletteCommands) ?? []
    }

    func channel(_ id: String) -> ChannelInfo? {
        _ = revision
        return client?.channel(channelId: id)
    }

    func tasks(in channelId: String) -> [TaskInfo] {
        _ = revision
        return client?.tasks(channelId: channelId) ?? []
    }

    func task(_ id: String) -> TaskInfo? {
        _ = revision
        return client?.task(taskId: id)
    }

    /// A channel's feed (Home's mixed feed for Home), with runs of activity folded.
    func feedBlocks(_ channelId: String) -> [FeedBlock] {
        _ = revision
        return client?.feedBlocks(channelId: channelId) ?? []
    }

    func feed(_ channelId: String) -> [MessageInfo] {
        _ = revision
        return client?.feed(channelId: channelId) ?? []
    }

    func thread(_ taskId: String) -> [MessageInfo] {
        _ = revision
        return client?.thread(taskId: taskId) ?? []
    }

    // MARK: Actions (false: not sent, and `notice` says why)

    /// Say something in a channel. `mode` is the composer's "Who decides" pick; with `task`, the
    /// words go to that task (Reply on a feed item).
    @discardableResult
    func say(
        channel: String, text: String, mode: ComposeMode = .auto, task: String? = nil,
        files: [FileToSend] = []
    ) -> Bool {
        run { try $0.say(channelId: channel, text: text, mode: mode, taskId: task, files: files) }
    }

    @discardableResult
    func answerChannel(_ channel: String, ask: String, option: String) -> Bool {
        run { try $0.answerChannel(channelId: channel, askId: ask, optionId: option) }
    }

    @discardableResult
    func reply(task: String, text: String, files: [FileToSend] = []) -> Bool {
        run { try $0.reply(taskId: task, text: text, files: files) }
    }

    @discardableResult
    func answer(task: String, ask: String, option: String) -> Bool {
        run { try $0.answer(taskId: task, askId: ask, optionId: option) }
    }

    @discardableResult
    func close(_ task: String) -> Bool {
        run { try $0.closeTask(taskId: task) }
    }

    @discardableResult
    func reopen(_ task: String) -> Bool {
        run { try $0.reopenTask(taskId: task) }
    }

    @discardableResult
    func resume(_ task: String) -> Bool {
        run { try $0.resumeTask(taskId: task) }
    }

    @discardableResult
    func restart(_ task: String) -> Bool {
        run { try $0.restartTask(taskId: task) }
    }

    @discardableResult
    func stop(_ task: String) -> Bool {
        run { try $0.stopTask(taskId: task) }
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

    @discardableResult
    func addGroup(name: String, emoji: String) -> Bool {
        run { try $0.addGroup(name: name, emoji: emoji) }
    }

    @discardableResult
    func addChannel(group: String, name: String, emoji: String = "", description: String = "") -> Bool {
        run { try $0.addChannel(groupId: group, name: name, emoji: emoji, description: description) }
    }

    // MARK: Row menus (the same lines as the Mac's, from the shared reorganise rules)

    /// The menu for a row key: "group:<id>", "channel:<id>" or "task:<id>".
    func rowMenu(_ key: String) -> [MenuEntry] {
        _ = revision
        return client?.rowMenu(rowKey: key) ?? []
    }

    /// Runs a line that acts at once (move, archive, stop, close and so on).
    @discardableResult
    func run(_ entry: MenuEntry, on key: String) -> Bool {
        run { try $0.runMenuEntry(rowKey: key, entry: entry) }
    }

    @discardableResult
    func rename(row key: String, to name: String) -> Bool {
        run { try $0.renameRow(rowKey: key, name: name) }
    }

    @discardableResult
    func setEmoji(row key: String, to emoji: String) -> Bool {
        run { try $0.setRowEmoji(rowKey: key, emoji: emoji) }
    }

    /// Whether a row can be picked up in Edit mode (the shared reorganise rules decide).
    func canDrag(_ key: String) -> Bool {
        _ = revision
        return client?.canDrag(rowKey: key) ?? false
    }

    /// Whether `dragged` would land on `onto` if dropped there.
    func canDrop(_ dragged: String, onto: String) -> Bool {
        _ = revision
        return client?.canDrop(dragged: dragged, onto: onto) ?? false
    }

    /// Drops a row on another: the laptop reorders its tree. Keys are "group:<id>" and "channel:<id>".
    @discardableResult
    func drop(_ dragged: String, onto: String) -> Bool {
        run { try $0.dropRow(dragged: dragged, onto: onto) }
    }

    /// Asks the host for the channel's AGENTS.md; it lands in `instructions`.
    func readInstructions(_ channel: String) {
        _ = run { try $0.readInstructions(channelId: channel) }
    }

    @discardableResult
    func writeInstructions(_ channel: String, text: String) -> Bool {
        run { try $0.writeInstructions(channelId: channel, text: text) }
    }

    /// Opens a document of a channel's folder in the viewer: asks the host for its text.
    func openDocument(channel: String, path: String) {
        document = OpenedDocument(channel: channel, path: path, state: .loading)
        if !run({ try $0.openDocument(channelId: channel, path: path) }) {
            document?.state = .refused(notice ?? "not connected to the host")
            notice = nil
        }
    }

    func closeDocument() {
        document = nil
    }

    private func run(_ action: (HoomateClient) throws -> Void) -> Bool {
        guard let client else {
            notice = "Not paired with a host."
            return false
        }
        do {
            try action(client)
            return true
        } catch {
            notice = Store.describe(error)
            return false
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

    /// Now, in the milliseconds the core's times use.
    static var nowMs: Int64 {
        Int64(Date().timeIntervalSince1970 * 1000)
    }

    static var version: String {
        Bundle.main.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String ?? "0"
    }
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
        case refused(String)
    }

    let channel: String
    /// Relative to the channel folder.
    let path: String
    var state: State

    var text: String? {
        if case .ready(let text) = state { return text }
        return nil
    }

    var name: String { documentName(path: path) }
    var isMarkdown: Bool { documentIsMarkdown(path: path) }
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

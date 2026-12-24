import HoomateCore
import Observation
import SwiftUI
import UIKit

/// A page over one of the four places.
enum Page: Hashable {
    case scheduled
    case channel(String)
    case task(String)
    case artefact(String)
    /// A file that was sent, which is no artefact.
    case file(channel: String, path: String)
    /// A channel's or a chat's artefacts.
    case files(String)
    case context(String)
    case settings
    /// One settings section, by its id ("channels", "agents", …).
    case section(String)
    case channelSettings(String)
    /// A channel's standing instructions.
    case instructions(String)

    /// What Recent keeps, and what is seen when the person leaves the page.
    var thing: OpenedThing? {
        switch self {
        case .channel(let id): .channel(id)
        case .task(let id): .task(id)
        case .artefact(let id): .artefact(id)
        default: nil
        }
    }
}

/// What comes up over the pages.
enum Sheet: Identifiable, Equatable {
    case ask
    case now
    /// `fromBox`: the words came from a channel's box, which empties once they are scheduled.
    case schedule(ScheduleForm, fromBox: String?)
    case name(MenuNode)
    case emoji(MenuNode)
    case move(MenuNode)
    /// Which channel takes on what a chat can't do.
    case handOver(chat: String, message: String)
    case newGroup
    /// In this group; or this chat becomes the channel.
    case newChannel(group: String?, chat: String?)

    var id: String {
        switch self {
        case .ask: "ask"
        case .now: "now"
        case .schedule(let form, _): "schedule:\(form.scheduleId ?? "new")"
        case .name(let node): "name:\(node)"
        case .emoji(let node): "emoji:\(node)"
        case .move(let node): "move:\(node)"
        case .handOver(_, let message): "handover:\(message)"
        case .newGroup: "newgroup"
        case .newChannel: "newchannel"
        }
    }
}

/// Where the person is: one of the four places, and the pages over it.
@MainActor
@Observable
final class Nav {
    private(set) var place: PlaceId = .home { didSet { barAway = false } }
    var path: [Page] = [] { didSet { barAway = false } }
    var sheet: Sheet?
    /// The artefact whose box is open.
    var asking: String? { didSet { barAway = false } }
    /// The bar is put away: a tap on the strip at the bottom brings it back.
    var focus = false
    /// The bar and its box make room for what is read, until the end, a tap or the way back up.
    private(set) var barAway = false
    /// How high they are.
    @ObservationIgnored var barRoom: CGFloat = 80
    /// The web page on the screen.
    @ObservationIgnored var web: OpenWebPage?
    /// The keyboard is up: the bar makes room for it.
    var typing = false
    /// Groups and channels are being arranged.
    var arranging = false
    /// Goes up when the open place should scroll to its top.
    private(set) var toTop = 0
    /// Done once the sheet has gone: a push while it still closes can be dropped.
    private var after: (() -> Void)?

    /// The four places in the bar. Scheduled is on Home.
    static let places: [PlaceId] = [.home, .chat, .channels, .artefacts]

    /// Goes to the top of a place.
    func go(_ to: PlaceId) {
        if to == .scheduled {
            open(.scheduled)
            return
        }
        guard sheet == nil else {
            then { self.go(to) }
            return
        }
        if place == to, path.isEmpty {
            toTop += 1
            return
        }
        arranging = false
        asking = nil
        place = to
        path = []
    }

    func open(_ page: Page) {
        guard sheet == nil else {
            then { self.open(page) }
            return
        }
        if path.last != page { path.append(page) }
        asking = nil
    }

    /// Opens a file that a page or a document links to: the artefact it is, or the file.
    func openFile(_ path: String, channel: String, store: Store) {
        if let id = store.read(nil, { $0.artefactAt(channelId: channel, path: path) }) {
            open(.artefact(id))
        } else {
            open(.file(channel: channel, path: path))
        }
    }

    /// Puts the bar away or brings it back. It stays on the four places, over an artefact's open
    /// box, and for who moves with VoiceOver or a switch.
    func putBar(away: Bool) {
        let stays = path.isEmpty || typing || asking != nil || UIAccessibility.isVoiceOverRunning
            || UIAccessibility.isSwitchControlRunning
        let away = away && !stays
        guard away != barAway else { return }
        withAnimation(.easeOut(duration: 0.22)) { barAway = away }
    }

    /// Back from the bar. In a web page it goes to the page before first.
    func back() {
        if web?.back() == true { return }
        if !path.isEmpty { path.removeLast() }
        asking = nil
    }

    /// Brings a sheet up, after the one that is open has closed.
    func show(_ next: Sheet) {
        then { self.sheet = next }
    }

    /// Runs `work` now, or once the open sheet has closed.
    func then(_ work: @escaping () -> Void) {
        if sheet == nil {
            work()
        } else {
            after = work
            sheet = nil
        }
    }

    func sheetClosed() {
        let work = after
        after = nil
        work?()
    }

    /// Goes where a row of Ask or find, or of Recent, leads. Sending is the asker's own.
    func follow(_ go: AskGo) {
        switch go {
        case .place(let to): self.go(to)
        case .channel(let id): open(.channel(id))
        case .task(let id): open(.task(id))
        case .artefact(let id): open(.artefact(id))
        case .settings: open(.settings)
        case .fill, .send: break
        }
    }
}

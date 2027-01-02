import HoomateCore
import SwiftUI
import UIKit

// What is around every page: the notices at the top, and at the bottom the page's box and the bar.

struct RootView: View {
    @Environment(Store.self) private var store
    @Environment(Nav.self) private var nav

    var body: some View {
        @Bindable var nav = nav
        Group {
            if store.paired {
                NavigationStack(path: $nav.path) {
                    root
                        .navigationDestination(for: Page.self) { PageView(page: $0) }
                }
                .sheet(item: $nav.sheet, onDismiss: { nav.sheetClosed() }) { SheetView(sheet: $0) }
            } else {
                PairingView()
            }
        }
        .foregroundStyle(Palette.text)
        .overlay(alignment: .top) { NoticePills() }
        .onChange(of: store.made) { _, id in
            // The channel that was just made has reached the phone.
            guard let id else { return }
            store.made = nil
            nav.then { nav.open(.channel(id)) }
        }
        .onReceive(
            NotificationCenter.default.publisher(for: UIResponder.keyboardWillShowNotification)
        ) { _ in nav.typing = true }
        .onReceive(
            NotificationCenter.default.publisher(for: UIResponder.keyboardWillHideNotification)
        ) { _ in nav.typing = false }
    }

    @ViewBuilder private var root: some View {
        switch nav.place {
        case .home, .scheduled: HomeView()
        case .chat: ChatView()
        case .channels: ChannelsView()
        case .artefacts: ArtefactsView(channelId: nil)
        }
    }
}

/// A page over a place.
struct PageView: View {
    let page: Page

    var body: some View {
        switch page {
        case .scheduled: ScheduledView()
        case .channel(let id): ChannelView(channelId: id)
        case .task(let id): TaskView(taskId: id)
        case .artefact(let id): ArtefactView(artefactId: id)
        case .file(let channel, let path): FileView(channelId: channel, path: path)
        case .files(let id): ArtefactsView(channelId: id)
        case .context(let id): ContextView(channelId: id)
        case .settings: SettingsView()
        case .section(let id): SettingsSectionView(sectionId: id)
        case .channelSettings(let id): ChannelSettingsView(channelId: id)
        case .instructions(let id): InstructionsView(channelId: id)
        }
    }
}

extension View {
    /// Puts a page between the notices and the bar, with its box over the bar.
    func framed<Box: View>(_ page: Page?, @ViewBuilder box: () -> Box) -> some View {
        modifier(PageFrame(page: page, box: box()))
    }

    func framed(_ page: Page?) -> some View {
        framed(page) { EmptyView() }
    }
}

private struct PageFrame<Box: View>: ViewModifier {
    @Environment(Store.self) private var store
    @Environment(Nav.self) private var nav
    let page: Page?
    let box: Box

    func body(content: Content) -> some View {
        content
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            .background(Palette.bg.ignoresSafeArea())
            .safeAreaInset(edge: .bottom, spacing: 0) {
                // The box stays alive while it makes room: it may hold words or files.
                let away = nav.barAway && page != nil
                VStack(spacing: 8) {
                    box
                    if !nav.typing { BottomBar(page: page) }
                }
                .padding(.horizontal, 12)
                .padding(.top, 10)
                .padding(.bottom, nav.typing ? 8 : 2)
                .background(alignment: .bottom) {
                    LinearGradient(
                        stops: [
                            .init(color: Palette.bg.opacity(0), location: 0),
                            .init(color: Palette.bg.opacity(0.94), location: 0.3),
                            .init(color: Palette.bg, location: 1),
                        ],
                        startPoint: .top, endPoint: .bottom
                    )
                    .ignoresSafeArea(edges: .bottom)
                    .allowsHitTesting(false)
                }
                .background {
                    GeometryReader { space in
                        Color.clear
                            .onAppear { nav.barRoom = space.size.height }
                            .onChange(of: space.size.height) { _, high in nav.barRoom = high }
                    }
                }
                .fixedSize(horizontal: false, vertical: away)
                .frame(height: away ? 0 : nil, alignment: .top)
                .opacity(away ? 0 : 1)
                .allowsHitTesting(!away)
                .accessibilityHidden(away)
            }
            // Words that scroll away don't run behind the clock.
            .overlay(alignment: .top) {
                Color.clear
                    .frame(height: 1)
                    .background(Palette.bg.opacity(0.96), ignoresSafeAreaEdges: .top)
                    .allowsHitTesting(false)
            }
            .toolbar(.hidden, for: .navigationBar)
            .onAppear { if let page { store.opened(page) } }
            .onDisappear { if let page { store.left(page) } }
    }
}

/// The page's words, scrolling. A second tap on the place in the bar goes to its top.
struct PageScroll<Content: View>: View {
    @Environment(Nav.self) private var nav
    var spacing: CGFloat = 8
    @ViewBuilder var content: Content

    var body: some View {
        ScrollViewReader { reader in
            ScrollView {
                VStack(alignment: .leading, spacing: spacing) {
                    content
                }
                .frame(maxWidth: .infinity, alignment: .leading)
                .padding(.horizontal, 16)
                .padding(.bottom, 14)
                .id("page")
                .makesRoom()
            }
            .scrollDismissesKeyboard(.interactively)
            .onChange(of: nav.toTop) { _, _ in
                withAnimation { reader.scrollTo("page", anchor: .top) }
            }
        }
    }
}

/// Under a page's name while the laptop can't be reached.
struct OfflineLine: View {
    @Environment(Store.self) private var store

    var body: some View {
        if let words {
            Text(words)
                .font(.footnote)
                .foregroundStyle(Palette.muted)
                .padding(.horizontal, 12)
                .padding(.vertical, 8)
                .frame(maxWidth: .infinity, alignment: .leading)
                .background(RoundedRectangle(cornerRadius: 12, style: .continuous).fill(Palette.panel))
                .accessibilityIdentifier("offline")
        }
    }

    private var words: String? {
        guard store.offline else { return store.laptopTrouble }
        return store.conn == .connecting ? "Connecting to your laptop…" : offlineLine()
    }
}

/// What was just done, with Undo, for a moment.
struct NoticePills: View {
    @Environment(Store.self) private var store

    var body: some View {
        VStack(spacing: 6) {
            ForEach(store.notices) { notice in
                HStack(spacing: 14) {
                    Text(notice.text)
                        .font(.subheadline)
                        .foregroundStyle(Palette.bg)
                        .fixedSize(horizontal: false, vertical: true)
                    if notice.undo != nil {
                        Button("Undo") { store.undo(notice) }
                            .font(.subheadline.weight(.bold))
                            .foregroundStyle(Palette.bg)
                            .accessibilityIdentifier("notice.undo")
                    }
                }
                .padding(.horizontal, 16)
                .padding(.vertical, 10)
                .background(RoundedRectangle(cornerRadius: 18, style: .continuous).fill(Palette.text))
                .shadow(color: .black.opacity(0.18), radius: 12, y: 4)
                .accessibilityElement(children: .contain)
                .accessibilityIdentifier("notice")
            }
        }
        .padding(.horizontal, 20)
        .padding(.top, 4)
        .animation(.easeOut(duration: 0.2), value: store.notices)
    }
}

// MARK: The bar

/// What the bar says about an open page, and the place a tap on it goes to the top of.
struct Location {
    let place: PlaceId
    let name: String
    let line: String

    @MainActor
    init(_ page: Page, store: Store) {
        switch page {
        case .artefact(let id):
            let info = store.artefact(id)
            place = .artefacts
            name = info?.row.name ?? "Artefact"
            line = info.map {
                $0.version > 1 ? "\($0.row.tag), version \($0.version)" : $0.row.tag
            } ?? "Removed"
        case .file(_, let path):
            place = .artefacts
            name = documentName(path: path)
            line = "File"
        case .task(let id):
            let task = store.task(id)
            place = .channels
            name = task?.title ?? "Task"
            line = task.flatMap { store.channel($0.channelId)?.name } ?? ""
        case .channel(let id), .files(let id), .context(let id), .channelSettings(let id),
             .instructions(let id):
            let channel = store.channel(id)
            let chat = channel?.chat ?? false
            place = chat ? .chat : .channels
            name = channel?.name ?? "Channel"
            switch page {
            case .files: line = "Artefacts"
            case .context: line = "Context"
            case .channelSettings: line = "Settings"
            case .instructions: line = "Instructions"
            default:
                let group = channel?.group ?? ""
                line = chat ? "Chat" : group.isEmpty ? "Channel" : group
            }
        case .scheduled:
            place = .home
            name = PlaceId.scheduled.name
            line = PlaceId.home.name
        case .settings:
            place = .home
            name = "Settings"
            line = PlaceId.home.name
        case .section(let id):
            place = .home
            name = SettingsSection.named(id)?.name ?? "Settings"
            line = "Settings"
        }
    }
}

/// The bar that floats at the bottom: the four places, or Back and what is open. Now is always
/// last, in its own circle.
struct BottomBar: View {
    @Environment(Store.self) private var store
    @Environment(Nav.self) private var nav
    let page: Page?

    var body: some View {
        if nav.focus, page != nil {
            // Focus: the bar is away, and this brings it back.
            Button { nav.focus = false } label: {
                Capsule().fill(Palette.faint).frame(width: 40, height: 5)
                    .frame(maxWidth: .infinity, minHeight: 28)
                    .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .accessibilityLabel("Leave focus")
            .accessibilityIdentifier("focus.leave")
        } else {
            VStack(spacing: 10) {
                if page == nil, nav.place != .chat { AskPill() }
                HStack(spacing: 8) {
                    HStack(spacing: 2) {
                        if let page {
                            onPage(page)
                        } else {
                            ForEach(Nav.places, id: \.self) { tab($0) }
                        }
                    }
                    .padding(.horizontal, 6)
                    .frame(maxWidth: .infinity)
                    .frame(height: 62)
                    .floating(RoundedRectangle(cornerRadius: 31, style: .continuous))
                    NowButton()
                }
            }
            // The bar's words stay readable and still fit.
            .dynamicTypeSize(...DynamicTypeSize.xLarge)
        }
    }

    private func tab(_ place: PlaceId) -> some View {
        let on = nav.place == place
        return Button { nav.go(place) } label: {
            VStack(spacing: 3) {
                Image(systemName: on ? place.icon + ".fill" : place.icon)
                    .font(.system(size: 19))
                    .frame(height: 24)
                    .overlay(alignment: .topTrailing) { badge(place).offset(x: 13, y: -5) }
                Text(place.name).font(.caption2.weight(on ? .semibold : .medium)).lineLimit(1)
            }
            .foregroundStyle(on ? Palette.accent : Palette.muted)
            .frame(maxWidth: .infinity, minHeight: 54)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityLabel(place.name)
        .accessibilityAddTraits(on ? .isSelected : [])
        .accessibilityIdentifier("place.\(place.name)")
    }

    @ViewBuilder private func badge(_ place: PlaceId) -> some View {
        if place == .home, store.waits > 0 {
            Text("\(store.waits)")
                .font(.system(size: 11, weight: .bold).monospacedDigit())
                .foregroundStyle(Palette.amber)
                .padding(.horizontal, 4)
                .frame(minWidth: 17, minHeight: 17)
                .background(Capsule().fill(Palette.amberSoft))
        } else if place == .artefacts, store.hasNewArtefacts {
            Circle().fill(Palette.accent).frame(width: 7, height: 7).offset(x: -4, y: 4)
        }
    }

    @ViewBuilder private func onPage(_ page: Page) -> some View {
        let at = Location(page, store: store)
        round("chevron.left", "Back", id: "bar.back") { nav.back() }
        Button { nav.go(at.place) } label: {
            HStack(spacing: 9) {
                Image(systemName: at.place.icon)
                    .font(.system(size: 17))
                    .foregroundStyle(Palette.accent)
                VStack(alignment: .leading, spacing: 0) {
                    Text(at.name)
                        .font(.system(size: 14.5, weight: .bold))
                        .foregroundStyle(Palette.text)
                        .lineLimit(1)
                    if !at.line.isEmpty {
                        Text(at.line).font(.caption2).foregroundStyle(Palette.muted).lineLimit(1)
                    }
                }
                Spacer(minLength: 0)
            }
            .frame(maxWidth: .infinity, minHeight: 50)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityLabel("\(at.name). Go to \(at.place.name)")
        .accessibilityIdentifier("bar.place")
        extras(page)
    }

    @ViewBuilder private func extras(_ page: Page) -> some View {
        switch page {
        case .channel(let id):
            if let channel = store.channel(id) {
                if channel.artefacts > 0 {
                    Button { nav.open(.files(id)) } label: {
                        HStack(spacing: 3) {
                            Image(systemName: PlaceId.artefacts.icon).font(.system(size: 16))
                            Text("\(channel.artefacts)").font(.footnote.weight(.semibold))
                        }
                        .foregroundStyle(Palette.muted)
                        .padding(.horizontal, 8)
                        .frame(minHeight: 44)
                        .contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                    .accessibilityLabel("Artefacts here, \(channel.artefacts)")
                    .accessibilityIdentifier("bar.artefacts")
                }
                options(.channel(id))
            }
        case .task(let id):
            options(.task(id))
        case .artefact(let id):
            if store.artefact(id) != nil {
                round(
                    "arrowshape.turn.up.left", "Ask about this, or ask for a change", id: "bar.ask",
                    on: nav.asking == id
                ) {
                    nav.asking = nav.asking == id ? nil : id
                }
                round("square.and.arrow.up", "Share", id: "bar.share") { store.take(id, to: .share) }
                options(.artefact(id))
            }
        default:
            EmptyView()
        }
    }

    private func options(_ node: MenuNode) -> some View {
        Menu {
            NodeLines(node: node)
            Divider()
            if case .artefact(let id) = node, let doc = store.document, doc.isFile(store.artefact(id)) {
                if documentIsHtml(path: doc.path) {
                    Button { nav.web?.reload() } label: {
                        Label("Reload", systemImage: "arrow.clockwise")
                    }
                }
            }
            Button { nav.focus = true } label: {
                Label("Focus", systemImage: "arrow.up.left.and.arrow.down.right")
            }
        } label: {
            Image(systemName: "ellipsis")
                .font(.system(size: 18))
                .foregroundStyle(Palette.muted)
                .frame(width: 42, height: 50)
                .contentShape(Rectangle())
        }
        .accessibilityLabel("Options")
        .accessibilityIdentifier("bar.options")
    }

    private func round(
        _ icon: String, _ label: String, id: String, on: Bool = false, action: @escaping () -> Void
    ) -> some View {
        Button(action: action) {
            Image(systemName: icon)
                .font(.system(size: 18, weight: .medium))
                .foregroundStyle(on ? Palette.accent : Palette.text)
                .frame(width: 42, height: 50)
                .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityLabel(label)
        .accessibilityIdentifier(id)
    }
}

extension View {
    /// Over the page: the card's colour, an edge and a soft shadow.
    func floating<S: InsettableShape>(_ shape: S) -> some View {
        background(shape.fill(Palette.card))
            .overlay(shape.strokeBorder(Palette.border))
            .shadow(color: .black.opacity(0.1), radius: 12, y: 4)
    }
}

/// How the agents stand, in a circle: a ring with how many work.
private struct NowButton: View {
    @Environment(Store.self) private var store
    @Environment(Nav.self) private var nav

    var body: some View {
        let now = store.now
        let running = Int(now?.running ?? 0)
        Button { nav.show(.now) } label: {
            ZStack {
                if running > 0 {
                    ProgressRing(
                        part: Double(now?.part ?? 0), size: 34, line: 3,
                        color: now?.moving == true ? Palette.accent : Palette.muted)
                } else {
                    Circle().stroke(Palette.border, lineWidth: 3).frame(width: 34, height: 34)
                }
                // Nothing works: no "0" that asks what it counts.
                if running > 0 {
                    Text("\(running)")
                        .font(.system(size: 14, weight: .bold).monospacedDigit())
                        .foregroundStyle(Palette.text)
                } else {
                    Image(systemName: "bolt.fill").font(.system(size: 13)).foregroundStyle(Palette.faint)
                }
            }
            .frame(width: 62, height: 62)
            .floating(Circle())
            .contentShape(Circle())
        }
        .buttonStyle(.plain)
        .accessibilityLabel("Now: \(now?.spoken ?? "")")
        .accessibilityIdentifier("bar.now")
    }
}

/// Opens the one box that asks, finds and schedules.
struct AskPill: View {
    @Environment(Nav.self) private var nav

    var body: some View {
        Button { nav.show(.ask) } label: {
            HStack(spacing: 10) {
                Image(systemName: "magnifyingglass").foregroundStyle(Palette.muted)
                Text("Ask, find or schedule").foregroundStyle(Palette.muted).lineLimit(1)
                Spacer(minLength: 0)
            }
            .font(.callout)
            .padding(.horizontal, 18)
            .frame(height: 50)
            .floating(Capsule())
            .contentShape(Capsule())
        }
        .buttonStyle(.plain)
        .accessibilityLabel("Ask, find or schedule")
        .accessibilityIdentifier("ask.open")
    }
}

/// The bar at the top is gone, and a swipe from the edge still goes back.
extension UINavigationController: UIGestureRecognizerDelegate {
    override open func viewDidLoad() {
        super.viewDidLoad()
        interactivePopGestureRecognizer?.delegate = self
    }

    public func gestureRecognizerShouldBegin(_ gestureRecognizer: UIGestureRecognizer) -> Bool {
        gestureRecognizer !== interactivePopGestureRecognizer || viewControllers.count > 1
    }
}

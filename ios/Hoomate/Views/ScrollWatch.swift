import HoomateCore
import SwiftUI
import UIKit

// The bottom bar makes room for what is read. When it goes and comes back is the core's rule
// (`bar_moved`); here a scroll view tells it where the words are.

/// Follows one scroll view, of any kind of page.
@MainActor
final class ScrollWatch: NSObject, UIGestureRecognizerDelegate {
    private weak var nav: Nav?
    private weak var view: UIScrollView?
    private var moves: NSKeyValueObservation?
    private var tap: UITapGestureRecognizer?
    private var feed = false
    /// Where the finger last turned round.
    private var from: Double = 0

    /// `feed`: it is read from its end.
    func follow(_ view: UIScrollView, nav: Nav, feed: Bool = false) {
        guard self.view !== view else { return }
        stop()
        self.view = view
        self.nav = nav
        self.feed = feed
        moves = view.observe(\.contentOffset) { [weak self] view, _ in
            MainActor.assumeIsolated { self?.moved(view) }
        }
        let tap = UITapGestureRecognizer(target: self, action: #selector(tapped))
        tap.cancelsTouchesInView = false
        tap.delegate = self
        view.addGestureRecognizer(tap)
        self.tap = tap
    }

    func stop() {
        moves = nil
        if let tap { view?.removeGestureRecognizer(tap) }
        tap = nil
        view = nil
    }

    private func moved(_ view: UIScrollView) {
        guard let nav, view.window != nil else { return }
        let insets = view.adjustedContentInset
        let at = Double(view.contentOffset.y + insets.top)
        let length = Double(view.contentSize.height + insets.top + insets.bottom - view.bounds.height)
        let finger = view.isTracking || view.isDragging || view.isDecelerating
        // Only a finger puts the bar away.
        if !finger { from = at }
        let next = barMoved(
            bar: BarState(away: nav.barAway, from: from), at: at, length: length,
            room: Double(nav.barRoom), feed: feed)
        from = next.from
        guard next.away != nav.barAway else { return }
        if finger {
            nav.putBar(away: next.away)
        } else {
            // This can come while the page is laid out.
            DispatchQueue.main.async { nav.putBar(away: false) }
        }
    }

    @objc private func tapped() { nav?.putBar(away: false) }

    func gestureRecognizer(
        _ gestureRecognizer: UIGestureRecognizer,
        shouldRecognizeSimultaneouslyWith other: UIGestureRecognizer
    ) -> Bool { true }
}

extension View {
    /// Behind the words of a scroll view: the bar makes room as they are read.
    func makesRoom(feed: Bool = false) -> some View {
        background(ScrollFinder(feed: feed).accessibilityHidden(true))
    }
}

/// Finds the scroll view it is in.
private struct ScrollFinder: UIViewRepresentable {
    @Environment(Nav.self) private var nav
    let feed: Bool

    func makeUIView(context: Context) -> Finder { Finder() }

    func updateUIView(_ view: Finder, context: Context) {
        view.found = { [nav, feed] in view.watch.follow($0, nav: nav, feed: feed) }
    }

    static func dismantleUIView(_ view: Finder, coordinator: ()) { view.watch.stop() }

    final class Finder: UIView {
        let watch = ScrollWatch()
        var found: ((UIScrollView) -> Void)? { didSet { find() } }

        override func didMoveToWindow() {
            super.didMoveToWindow()
            find()
        }

        private func find() {
            guard window != nil else { return }
            var up = superview
            while let view = up {
                if let scroll = view as? UIScrollView {
                    found?(scroll)
                    return
                }
                up = view.superview
            }
        }
    }
}

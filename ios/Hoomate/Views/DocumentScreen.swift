import HoomateCore
import InkunoMarkdown
import SwiftUI

/// A result file, pushed from its chip: 📄 and the file name on top, Copy, and Read, Live or Source.
/// The host reads the file; the screen shows "Opening…" until the text comes, or the host's
/// reason when it refuses.
///
/// Markdown is drawn by Inkuno's reader and a picture by Inkuno's picture viewer (its Swift package
/// InkunoMarkdown, from ios/Vendor): the same styling, tables, figures and zoom as Inkuno,
/// read-only. An HTML page reads as Markdown (Rust turns it). Any other file shows as plain text,
/// with no modes.
struct DocumentScreen: View {
    @Environment(Store.self) private var store
    let channelId: String
    let path: String
    @State private var mode: MarkdownReaderMode = .read
    @State private var reader = MarkdownReaderController()
    @State private var copied = false
    /// A picture at its own size (scroll to see the rest), instead of fitted to the screen.
    @State private var fullSize = false

    var body: some View {
        let doc = store.document.flatMap { $0.channel == channelId && $0.path == path ? $0 : nil }
        // Markdown, or an HTML page that Rust turns into Markdown for the reader.
        let markdown = documentReadsAsPage(path: path)
        let picture = showsPicture(doc)
        content(doc, markdown: markdown)
            .navigationTitle(titleEmoji(picture: picture) + " " + documentName(path: path))
            .navigationBarTitleDisplayMode(.inline)
            .safeAreaInset(edge: .top, spacing: 0) {
                VStack(spacing: 0) {
                    ConnectionBanner()
                    if markdown, doc?.text != nil {
                        Picker("Mode", selection: $mode) {
                            ForEach(MarkdownReaderMode.allCases) { Text($0.title).tag($0) }
                        }
                        .pickerStyle(.segmented)
                        .padding(.horizontal, 16)
                        .padding(.top, 4)
                        .padding(.bottom, 8)
                        .background(Palette.bg)
                        .accessibilityIdentifier("document.mode")
                    }
                }
            }
            .toolbar {
                // The title, with "HTML, read as Markdown" under a page, as the prototype's.
                ToolbarItem(placement: .principal) {
                    VStack(spacing: 0) {
                        Text(titleEmoji(picture: picture) + " " + documentName(path: path))
                            .font(.headline)
                            .lineLimit(1)
                            .truncationMode(.middle)
                        if isHTML {
                            Text("HTML, read as Markdown")
                                .font(.caption)
                                .foregroundStyle(.secondary)
                                .lineLimit(1)
                        }
                    }
                }
                if picture {
                    // A picture: "Full size" or "Fit" in words, as the prototype's.
                    ToolbarItem(placement: .topBarTrailing) {
                        Button(fullSize ? "Fit" : "Full size") {
                            fullSize.toggle()
                        }
                        .accessibilityLabel(fullSize ? "Fit to screen" : "Full size")
                        .accessibilityIdentifier("document.zoom")
                    }
                }
                if !picture {
                    ToolbarItem(placement: .topBarTrailing) {
                        Button {
                            if let text = doc?.text {
                                UIPasteboard.general.string = text
                                copied = true
                            }
                        } label: {
                            Image(systemName: copied ? "checkmark" : "doc.on.doc")
                        }
                        .disabled(doc?.text == nil)
                        .accessibilityLabel("Copy Markdown")
                        .accessibilityIdentifier("document.copy")
                    }
                }
            }
            .onAppear {
                if doc == nil { store.openDocument(channel: channelId, path: path) }
            }
            .onDisappear {
                if store.document?.path == path { store.closeDocument() }
            }
    }

    /// An HTML page, which the reader shows as Markdown.
    private var isHTML: Bool {
        let lower = path.lowercased()
        return lower.hasSuffix(".html") || lower.hasSuffix(".htm")
    }

    /// 🖼️ for a picture, 🌐 for an HTML page, 📄 for the rest, as the prototype's titles.
    private func titleEmoji(picture: Bool) -> String {
        if picture { return "🖼️" }
        return isHTML ? "🌐" : "📄"
    }

    private func showsPicture(_ doc: OpenedDocument?) -> Bool {
        if case .picture? = doc?.state { return true }
        return false
    }

    @ViewBuilder
    private func content(_ doc: OpenedDocument?, markdown: Bool) -> some View {
        switch doc?.state {
        case .ready(let text):
            if markdown {
                MarkdownReaderView(
                    controller: reader, text: documentTextToShow(path: path, text: text), mode: mode)
                    .padding(.horizontal, 18)
                    .accessibilityIdentifier("document.text")
            } else {
                ScrollView {
                    Text(text)
                        .font(.system(.footnote, design: .monospaced))
                        .textSelection(.enabled)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .padding(16)
                }
                .accessibilityIdentifier("document.text")
            }
        case .picture(let data):
            if let image = UIImage(data: data), fullSize {
                // Full size: one image point to one screen point, scrolled both ways.
                ScrollView([.horizontal, .vertical]) {
                    Image(uiImage: image)
                }
                .accessibilityElement(children: .combine)
                .accessibilityLabel(documentName(path: path))
                .accessibilityIdentifier("document.picture")
            } else if let image = UIImage(data: data) {
                // Inkuno's picture viewer, the same as Inkuno's own: fitted, never enlarged, with
                // its name and size; pinch zooms and a double tap toggles.
                PictureViewer(image: image, name: documentName(path: path))
                    .id(path)
                    .accessibilityElement(children: .combine)
                    .accessibilityLabel(documentName(path: path))
                    .accessibilityIdentifier("document.picture")
            } else {
                Text("Could not show \(documentName(path: path))")
                    .foregroundStyle(.secondary)
                    .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
                    .padding(16)
            }
        case .refused(let reason):
            VStack(alignment: .leading, spacing: 4) {
                Text("Could not open \(documentName(path: path))").foregroundStyle(.red)
                Text(reason).foregroundStyle(.secondary)
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
            .padding(16)
        case .loading, nil:
            Text("Opening \(documentName(path: path))…")
                .foregroundStyle(.secondary)
                .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
                .padding(16)
        }
    }
}

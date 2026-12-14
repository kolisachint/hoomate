import HoomateCore
import InkunoMarkdown
import SwiftUI

/// A result file, pushed from its chip: 📄 and the file name on top, Copy, and Read, Live or Source.
/// The host reads the file; the screen shows "Opening…" until the text comes, or the host's
/// reason when it refuses.
///
/// Markdown is drawn by Inkuno's reader (its Swift package InkunoMarkdown, from ios/Vendor): the
/// same styling, tables and figures as Inkuno, read-only. A file that is not Markdown shows as
/// plain text, with no modes.
struct DocumentScreen: View {
    @Environment(Store.self) private var store
    let channelId: String
    let path: String
    @State private var mode: MarkdownReaderMode = .read
    @State private var reader = MarkdownReaderController()
    @State private var copied = false

    var body: some View {
        let doc = store.document.flatMap { $0.channel == channelId && $0.path == path ? $0 : nil }
        let markdown = documentIsMarkdown(path: path)
        content(doc, markdown: markdown)
            .navigationTitle("📄 " + documentName(path: path))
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
                        .padding(.vertical, 8)
                        .background(.bar)
                        .accessibilityIdentifier("document.mode")
                    }
                }
            }
            .toolbar {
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
            .onAppear {
                if doc == nil { store.openDocument(channel: channelId, path: path) }
            }
            .onDisappear {
                if store.document?.path == path { store.closeDocument() }
            }
    }

    @ViewBuilder
    private func content(_ doc: OpenedDocument?, markdown: Bool) -> some View {
        switch doc?.state {
        case .ready(let text):
            if markdown {
                MarkdownReaderView(controller: reader, text: text, mode: mode)
                    .padding(.horizontal, 16)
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

/// A result's files, one chip each (📄 and the title); a tap opens it.
struct DocumentChips: View {
    let documents: [DocumentInfo]
    let open: (DocumentInfo) -> Void

    var body: some View {
        ScrollView(.horizontal, showsIndicators: false) {
            HStack(spacing: 6) {
                ForEach(documents, id: \.path) { doc in
                    Button { open(doc) } label: {
                        Text("📄 " + doc.title)
                            .font(.footnote)
                            .lineLimit(1)
                            .padding(.horizontal, 10)
                            .padding(.vertical, 6)
                            .background(
                                RoundedRectangle(cornerRadius: 8).fill(Color(.secondarySystemBackground)))
                    }
                    .buttonStyle(.plain)
                    .accessibilityIdentifier("document.chip.\(doc.path)")
                }
            }
        }
    }
}

import HoomateCore
import SwiftUI

/// 📎 Files: every file the person sent and every file an agent made, newest first, as the
/// shared core lists them. A tap opens the file in the document viewer.
struct FilesScreen: View {
    @Environment(Store.self) private var store
    @Binding var path: [Route]

    var body: some View {
        let files = store.files
        let title = store.filesRow.map { "\($0.emoji) \($0.label)" } ?? "📎 Files"
        List {
            ForEach(files, id: \.rowKey) { file in
                Button {
                    path.append(.document(channel: file.channelId, path: file.path))
                } label: {
                    FileRow(file: file)
                }
                .accessibilityIdentifier("files.row.\(file.path)")
            }
        }
        .listStyle(.plain)
        .overlay {
            if files.isEmpty {
                ContentUnavailableView("No files yet", systemImage: "paperclip")
            }
        }
        .safeAreaInset(edge: .top, spacing: 0) { ConnectionBanner() }
        .navigationTitle(title)
        .navigationBarTitleDisplayMode(.inline)
        .accessibilityIdentifier("files.list")
    }
}

/// One file: its icon, its name, and "Output · Markdown · 🌱 Garden plan › Seed kits".
private struct FileRow: View {
    let file: FileInfo

    var body: some View {
        HStack(spacing: 12) {
            Text(file.icon).font(.title3)
            VStack(alignment: .leading, spacing: 2) {
                Text(file.name).foregroundStyle(.primary).lineLimit(1)
                Text("\(file.way) · \(file.kind) · \(file.origin)")
                    .font(.footnote)
                    .foregroundStyle(.secondary)
                    .lineLimit(1)
            }
            Spacer(minLength: 4)
            Text(ago(thenMs: file.atMs, nowMs: Store.nowMs))
                .font(.caption)
                .foregroundStyle(.tertiary)
        }
        .frame(minHeight: 44)
        .contentShape(Rectangle())
    }
}

extension FileInfo {
    /// Unique in the list: the same path can be in two channels' folders.
    var rowKey: String { "\(channelId)/\(path)" }
}

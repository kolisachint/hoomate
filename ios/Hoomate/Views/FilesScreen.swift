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
            if !files.isEmpty {
                // One grey card of rows, as the prototype's phone.
                Section {
                    ForEach(files, id: \.rowKey) { file in
                        Button {
                            path.append(.document(channel: file.channelId, path: file.path))
                        } label: {
                            FileRow(file: file)
                        }
                        // Plain, so the title and the line keep their colours (not the list's accent).
                        .buttonStyle(.plain)
                        .listRowBackground(Palette.panel)
                        .accessibilityIdentifier("files.row.\(file.path)")
                    }
                }
            }
        }
        .listStyle(.insetGrouped)
        .scrollContentBackground(.hidden)
        .background(Palette.bg)
        .listSectionSpacing(.compact)
        .environment(\.defaultMinListRowHeight, 48)
        .overlay {
            if files.isEmpty {
                ContentUnavailableView(
                    emptyFilesTitle(), systemImage: "paperclip",
                    description: Text(emptyFilesDetail()))
            }
        }
        .safeAreaInset(edge: .top, spacing: 0) { ConnectionBanner() }
        .navigationTitle(title)
        .navigationBarTitleDisplayMode(.inline)
        .toolbar {
            ToolbarItem(placement: .principal) {
                VStack(spacing: 0) {
                    Text(title).font(.headline).lineLimit(1)
                    Text("Newest first").font(.caption).foregroundStyle(.secondary).lineLimit(1)
                }
            }
        }
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("files.list")
    }
}

/// One file, as the prototype's row: its kind icon on the left, its name, "Output · Markdown ·
/// 🌱 Garden plan › Seed kits" under it, and the time on the right.
private struct FileRow: View {
    let file: FileInfo
    @ScaledMetric(relativeTo: .title3) private var iconWidth: CGFloat = 26

    var body: some View {
        HStack(spacing: 11) {
            Text(file.icon).font(.title3).frame(minWidth: iconWidth)
            VStack(alignment: .leading, spacing: 1) {
                Text(file.name).font(.callout).foregroundStyle(.primary).lineLimit(1)
                Text("\(file.way) · \(file.kind) · \(file.origin)")
                    .font(.footnote)
                    .foregroundStyle(.secondary)
                    .lineLimit(1)
            }
            Spacer(minLength: 4)
            Text(ago(thenMs: file.atMs, nowMs: Store.nowMs))
                .font(.footnote)
                .foregroundStyle(.secondary)
            Image(systemName: "chevron.right")
                .font(.footnote.weight(.semibold))
                .foregroundStyle(Palette.faint)
        }
        .frame(minHeight: 48)
        .contentShape(Rectangle())
    }
}

extension FileInfo {
    /// Unique in the list: the same path can be in two channels' folders.
    var rowKey: String { "\(channelId)/\(path)" }
}

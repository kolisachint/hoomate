import SwiftUI
import UIKit

/// The first screen: paste the line `hoomate pair` prints on the laptop.
struct PairingView: View {
    @Environment(Store.self) private var store
    @State private var line = ""
    @State private var problem: String?

    var body: some View {
        VStack(alignment: .leading, spacing: 20) {
            Spacer()
            Image("BrandTile")
                .resizable()
                .frame(width: 72, height: 72)
                .accessibilityHidden(true)
            Text("Pair with your laptop")
                .font(.largeTitle.bold())
            Text("On the laptop, run `hoomate pair` and paste the line it prints. It starts with hoomate://.")
                .foregroundStyle(.secondary)
            TextField("hoomate://host:7466?token=…", text: $line, axis: .vertical)
                .textInputAutocapitalization(.never)
                .autocorrectionDisabled()
                .font(.system(.body, design: .monospaced))
                .padding(12)
                .background(RoundedRectangle(cornerRadius: 12, style: .continuous).fill(Palette.card))
                .accessibilityIdentifier("pair.field")
            if let problem {
                Text(problem)
                    .font(.footnote)
                    .foregroundStyle(Palette.red)
            }
            HStack {
                Button("Paste") {
                    if let text = UIPasteboard.general.string { line = text }
                }
                .buttonStyle(.bordered)
                .frame(minHeight: 44)
                Spacer()
                Button("Connect") { problem = store.pair(line) }
                    .buttonStyle(.borderedProminent)
                    .frame(minHeight: 44)
                    .disabled(line.trimmingCharacters(in: .whitespaces).isEmpty)
                    .accessibilityIdentifier("pair.connect")
            }
            Spacer()
            Spacer()
        }
        .padding(24)
        .background(Palette.bg.ignoresSafeArea())
    }
}

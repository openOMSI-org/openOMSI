import SwiftUI

/// Add-ons (`launcher/ui/js/pages/addons.js`): projects others make for openOMSI, each a link to its own page.
struct AddonsPage: View {
    @Environment(LauncherStore.self) private var store
    @Environment(\.compactLayout) private var compact
    @State private var list: [Addon]?
    @State private var error = ""
    @State private var leaving: Addon?

    struct Addon: Decodable, Identifiable, Sendable {
        var id: String
        var name: String
        var author: String
        var description: String
        var homepage: String
        var icon: String?
        var tags: [String]?
        var translations: [String: String]?
    }

    var body: some View {
        PageScroll("Add-ons", subtitle: "Projects made for openOMSI by others. Their own websites say what they do and how to get them.") {
            if !error.isEmpty {
                Notice(text: String(localized: "The add-on list could not be loaded. Check the internet connection and try again.") + "\n" + error, kind: .danger)
                Button { Task { await read() } } label: { Label("Refresh", systemImage: "arrow.clockwise") }.buttonStyle(.secondary)
            } else if let list, list.isEmpty {
                Card { EmptyState(icon: "globe", title: "No add-on yet") }
            } else if list == nil {
                ProgressView().controlSize(.small)
            }
            LazyVGrid(columns: [GridItem(.adaptive(minimum: compact ? 280 : 340), spacing: 16, alignment: .top)], spacing: 16) {
                ForEach(list ?? []) { card($0) }
            }
        }
        .task { await read() }
        .confirm("Open the website?", item: $leaving) { a in
            Button("Open website") { Platform.openURL(a.homepage) }
        } message: { a in
            Text(verbatim: tr("Opens {site} in your browser. The website is not part of openOMSI.", ["site": URL(string: a.homepage)?.host() ?? a.homepage]))
        }
    }

    private func card(_ a: Addon) -> some View {
        Card {
            HStack(spacing: 12) {
                DataPicture(url: a.icon, icon: "globe").frame(width: 44, height: 44).clipShape(RoundedRectangle(cornerRadius: 8))
                VStack(alignment: .leading, spacing: 2) {
                    Text(verbatim: a.name).font(.inter(15, .semibold))
                    Text(verbatim: tr("by {author}", ["author": a.author])).font(.inter(12)).foregroundStyle(Theme.muted)
                }
            }
            Text(verbatim: a.translations?[Locale.current.language.languageCode?.identifier ?? ""] ?? a.description)
                .font(.inter(13)).foregroundStyle(Theme.text2).fixedSize(horizontal: false, vertical: true)
            if let tags = a.tags, !tags.isEmpty {
                Scroll(.horizontal) { HStack(spacing: 6) { ForEach(tags, id: \.self) { Tag(text: $0) } } }.scrollIndicators(.never)
            }
            Button { leaving = a } label: { Label("Open website", systemImage: "arrow.up.right.square") }.buttonStyle(.secondary)
        }
    }

    private func read() async {
        error = ""
        do { list = try await offMain { try Bridge.api([Addon].self, "addons") } } catch { self.error = error.localizedDescription }
    }
}

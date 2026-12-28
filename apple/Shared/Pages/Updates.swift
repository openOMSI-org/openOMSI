import SwiftUI

/// Settings → General → Updates, in a Mac copy that is not from the App Store.
// shortcut: opens the release's page rather than install it: the release holds the web launcher's app, not this one
struct UpdateRow: View {
    @Environment(LauncherStore.self) private var store
    @State private var status: Status?
    @State private var news = false

    struct Status: Decodable, Sendable {
        var state: String
        var message: String?
        var current: String?
        var allowed: Bool?
        var repo: String?
        var release: Release?
        struct Release: Decodable, Sendable { var version: String; var page: String? }
    }

    var body: some View {
        HStack(spacing: 8) {
            Text(verbatim: line).font(.inter(13)).foregroundStyle(status?.state == "failed" ? Theme.danger : Theme.text2)
            Spacer()
            if status?.state == "available", let page = status?.release?.page ?? status?.repo {
                Button("Open on GitHub") { Platform.openURL(page) }.buttonStyle(.launcher(.primary, small: true))
            } else {
                Button("Check now") { Task { await check(again: true) } }.buttonStyle(.launcher(.plain, small: true)).disabled(status?.state == "checking")
            }
            Button("What's new") { news = true }.buttonStyle(.launcher(.ghost, small: true))
        }
        .task { if store.flag("update_check", true) { await check(again: false) } }
        .sheet(isPresented: $news) { Changelog().launcherSheet(store) }
    }

    private var line: String {
        switch status?.state {
        case "checking": String(localized: "Looking for updates…")
        case "up_to_date": tr("openOMSI {version} is the latest version.", ["version": status?.current ?? store.version])
        case "available": tr("openOMSI {version} is available", ["version": status?.release?.version ?? ""])
        case "failed": status?.message ?? ""
        default: ""
        }
    }

    private func check(again: Bool) async {
        status = await store.ask(Status.self, "update_check", ["again": again])
        while status?.state == "checking", !Task.isCancelled {
            try? await Task.sleep(for: .milliseconds(700))
            status = await store.ask(Status.self, "update_status")
        }
    }
}

/// The notes of every release, newest first.
struct Changelog: View {
    @Environment(\.dismiss) private var dismiss
    @State private var releases = Releases.shared
    @State private var error = ""
    @State private var open: Set<String> = []

    var body: some View {
        PickerFrame(title: "What's new") {
            Scroll {
                LazyVStack(alignment: .leading, spacing: 8) {
                    if !error.isEmpty { Notice(text: error, kind: .danger) } else if releases.list == nil { HStack(spacing: 8) { ProgressView().controlSize(.small); Text("Asking GitHub for the releases…").foregroundStyle(Theme.muted) } }
                    ForEach(releases.list ?? []) { r in
                        ListItem(title: "openOMSI \(r.version)", subtitle: r.date ?? "", selected: open.contains(r.version)) { open.formSymmetricDifference([r.version]) } trailing: {
                            if r.beta == true { Tag(text: String(localized: "Beta")) }
                            if r.current == true { Tag(text: String(localized: "Installed"), kind: .accent) } else if r.latest == true { Tag(text: String(localized: "Latest"), kind: .ok) }
                        }
                        if open.contains(r.version) { ReleaseNotes(text: r.notes ?? "").padding(.horizontal, 14).padding(.bottom, 10) }
                    }
                }
                .padding(.horizontal, 20)
            }
        } foot: {
            Spacer()
            Button("Close") { dismiss() }.buttonStyle(.primary)
        }
        .task {
            do {
                try await releases.load()
                open = Set(releases.installed.map { [$0.version] } ?? [])
            } catch {
                self.error = error.localizedDescription
            }
        }
    }
}

struct Release: Decodable, Identifiable, Sendable {
    var version: String
    var date: String?
    var notes: String?
    var current: Bool?
    var latest: Bool?
    var beta: Bool?
    var id: String { version }

    /// What the first entries of the notes are called.
    var headlines: [String] {
        (notes ?? "").split(whereSeparator: \.isNewline).compactMap { $0.firstMatch(of: #/^[-*] \*\*(.+?)\*\*/#).map { String($0.1) } }.prefix(3).map { $0 }
    }
}

/// The releases, asked of GitHub once a session.
@MainActor
@Observable
final class Releases {
    static let shared = Releases()
    private(set) var list: [Release]?
    private(set) var headlines: [String] = []
    var installed: Release? { list?.first { $0.current == true } ?? list?.first }

    private struct Reply: Decodable, Sendable { var list: [Release] }

    func load() async throws {
        guard list == nil else { return }
        list = try await offMain { try Bridge.api(Reply.self, "versions").list }
        headlines = installed?.headlines ?? []
    }
}

private struct ReleaseNotes: View {
    var text: String

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            ForEach(Array(text.split(whereSeparator: \.isNewline).map { $0.trimmingCharacters(in: .whitespaces) }.enumerated()), id: \.offset) { _, line in
                if line.hasPrefix("#") {
                    Text(inline(String(line.drop { $0 == "#" }))).font(.inter(14.5, .semibold)).padding(.top, 6)
                } else if line.hasPrefix("- ") || line.hasPrefix("* ") {
                    HStack(alignment: .firstTextBaseline, spacing: 8) { Text(verbatim: "•"); Text(inline(String(line.dropFirst(2)))) }.font(.inter(13)).foregroundStyle(Theme.text2)
                } else if !line.hasPrefix("<img"), !line.hasPrefix("!["), !line.hasPrefix("|") {
                    Text(inline(line)).font(.inter(13)).foregroundStyle(Theme.text2)
                }
            }
        }
        .textSelection(.enabled)
        .fixedSize(horizontal: false, vertical: true)
    }

    private func inline(_ s: String) -> AttributedString {
        (try? AttributedString(markdown: s.trimmingCharacters(in: .whitespaces))) ?? AttributedString(s)
    }
}

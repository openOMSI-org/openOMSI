import SwiftUI

/// What is new in the companies a player runs together with others
/// (`launcher/ui/js/pages/shared-news.js`).
struct CompanyNotice: Codable, Equatable, Sendable {
    var company, name, kind, who, about, date: String
}

struct CompanyNote: Decodable, Equatable, Identifiable, Sendable {
    var id: Int
    var date, by, text: String
}

struct CompanyEvent: Codable, Equatable, Sendable {
    var date, by, what, about, member: String
    var n: Int
}

private let noteMax = 280

func shortDay(_ iso: String) -> String { careerDay(iso).formatted(.dateTime.day().month(.abbreviated)) }

extension LauncherStore {
    /// Nobody in a company asks nothing.
    @discardableResult func lookForNotices() async -> Bool {
        struct List: Decodable, Sendable { var open: Bool; var companies: [JSON] }
        guard let list = try? await offMain({ try Bridge.api(List.self, "shared_company_list") }), list.open else { return false }
        if list.companies.isEmpty { companyNotices = [] }
        else if let now = try? await offMain({ try Bridge.api([CompanyNotice].self, "shared_company_notices") }) { companyNotices = now }
        return true
    }

    func watchCompanies() async {
        guard await lookForNotices() else { return }
        while !Task.isCancelled {
            try? await Task.sleep(for: .seconds(300))
            if snapshot.instances.isEmpty, !(inProcess && snapshot.in_game) { await lookForNotices() }
        }
    }

    /// The player looks at a company now.
    func seen(company id: String) async {
        guard (try? await offMain({ try Bridge.api(Bool.self, "shared_company_seen", ["id": id]) })) != nil else { return }
        companyNotices.removeAll { $0.company == id }
    }
}

struct SharedNotices: View {
    var open: (String) -> Void
    @Environment(LauncherStore.self) private var store

    var body: some View {
        if !store.companyNotices.isEmpty {
            Card("New for you") {
                ForEach(Array(store.companyNotices.enumerated()), id: \.offset) { _, n in
                    ListItem(title: text(n), subtitle: [n.name, n.date.isEmpty ? "" : shortDay(n.date)].filter { !$0.isEmpty }.joined(separator: " | "), icon: icon(n.kind), selected: false) { open(n.company) }
                }
            }
        }
    }

    private func text(_ n: CompanyNotice) -> String {
        let key = CareerModel.shared.model("noticeKey", n.kind).string ?? ""
        return tr(key, ["who": n.who.isEmpty ? String(localized: "Somebody who has left") : n.who, "about": n.about])
    }

    private func icon(_ kind: String) -> String {
        switch kind {
        case "duty": "calendar"
        case "offer": "questionmark.circle.fill"
        case "asks": "person.2.fill"
        case "accepted": "checkmark"
        default: "text.bubble.fill"
        }
    }
}

struct SharedNews: View {
    var id: String
    var told: SharedTold
    var c: SharedTold.Company
    var role: String
    var act: @MainActor ([String: Any]) async -> Bool
    @Environment(LauncherStore.self) private var store
    @State private var text = ""
    @State private var busy = false

    var body: some View {
        Card("Messages") {
            if role != "trainee" {
                TextField("A message for everybody in the company", text: $text, axis: .vertical)
                    .textFieldStyle(.plain).font(.inter(14)).lineLimit(2...5)
                    .padding(.horizontal, 10).padding(.vertical, 8).fieldBackground()
                    .onChange(of: text) { if text.count > noteMax { text = String(text.prefix(noteMax)) } }
                HStack {
                    Spacer()
                    Button("Send") { write() }.buttonStyle(.launcher(.primary, small: true)).disabled(busy || text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
                }
            }
            if notes.isEmpty { EmptyState(icon: "text.bubble", text: "No messages yet.") }
            ForEach(notes) { n in
                HStack(alignment: .top, spacing: 8) {
                    VStack(alignment: .leading, spacing: 2) {
                        Text(verbatim: "\(name(n.by)) | \(shortDay(n.date))").font(.inter(12.5)).foregroundStyle(Theme.muted)
                        Text(verbatim: n.text).font(.inter(14)).textSelection(.enabled).fixedSize(horizontal: false, vertical: true)
                    }
                    Spacer(minLength: 0)
                    if CareerModel.shared.model("noteRights", role, n.by == told.me).bool == true {
                        Button { Task { _ = await act(["do": "erase", "note": n.id]) } } label: { Image(systemName: "trash") }.buttonStyle(.launcher(.ghost, small: true)).help("Delete").accessibilityLabel("Delete")
                    }
                    if n.by != told.me { ReportName(company: id, name: n.text, member: n.by) }
                }
            }
        }
        .task(id: notes.first?.id) { await store.seen(company: id) }
        Card("What was done", hint: "The last 30 days") {
            let done = (c.events ?? []).compactMap(row)
            if done.isEmpty { EmptyState(icon: "calendar", text: "Nothing yet.") }
            ForEach(Array(done.enumerated()), id: \.offset) { _, e in
                HStack(alignment: .firstTextBaseline, spacing: 8) {
                    Text(verbatim: e.0).font(.inter(12.5)).foregroundStyle(Theme.muted).frame(width: 64, alignment: .leading)
                    Text(verbatim: e.1).font(.inter(14)).fixedSize(horizontal: false, vertical: true)
                    Spacer(minLength: 0)
                }
            }
        }
    }

    private var notes: [CompanyNote] { c.notes ?? [] }
    private func name(_ id: String) -> String { c.members.first { $0.id == id }?.name ?? String(localized: "Somebody who has left") }

    private func row(_ e: CompanyEvent) -> (String, String)? {
        guard let key = CareerModel.shared.model("eventKey", e.what).string else { return nil }
        let about = e.what == "set_role" ? roles.first { $0.0 == e.about }.map { String(localized: String.LocalizationValue($0.1)) } ?? "" : e.about
        return (shortDay(e.date), tr(key, ["name": name(e.by), "member": name(e.member), "n": "\(e.n)", "about": about]))
    }

    private func write() {
        busy = true
        Task {
            if await act(["do": "write", "text": text]) { text = "" }
            busy = false
        }
    }
}

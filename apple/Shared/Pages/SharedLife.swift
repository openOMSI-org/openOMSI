import SwiftUI

/// What a company with several players keeps of its members' weeks, its own looks and its buses
/// (`shared-results.js`, `shared-profile.js` and `shared-logbook.js` in launcher/ui/js/pages).
struct CompanyWeek: Codable, Equatable, Sendable {
    var from: String
    var trips: Int
    var metres, mark: Double
    var pay, bonus: Int
}

struct CompanyTarget: Codable, Equatable, Sendable { var trips, bonus: Int }

private struct Ranked: Codable, Identifiable {
    var id, name: String
    var place, trips: Int
    var metres, mark: Double
    var pay, bonus: Int
}

struct SharedResults: View {
    var told: SharedTold
    var c: SharedTold.Company
    var boss: Bool
    var act: ([String: Any]) -> Void
    @State private var asked = ""
    @State private var by = "trips"

    private static let trips = [0, 3, 5, 10, 15, 20, 30, 50]
    private static let bonuses = [0, 25, 50, 100, 200, 500, 1000]
    private static let shares = [0, 10, 20, 25, 30, 35, 40, 50, 60, 70, 80]

    private func among(_ all: [Int], _ n: Int, _ label: (Int) -> String) -> [(value: String, label: String)] {
        Set(all + [n]).sorted().map { (value: "\($0)", label: label($0)) }
    }

    var body: some View {
        target
        ranking
    }

    private var target: some View {
        let goal = c.target ?? CompanyTarget(trips: 0, bonus: 0)
        let monday = CareerModel.shared.model("mondayOf", told.today ?? "").string ?? ""
        let driven = c.members.first { $0.id == told.me }?.weeks?.first { $0.from == monday }?.trips ?? 0
        let none = String(localized: "No target")
        return Block(title: "Weekly target") {
            Text("Whoever drives this many trips from Monday to Sunday gets the bonus once.").font(.inter(12.5)).foregroundStyle(Theme.muted)
            if goal.trips > 0 {
                Text(verbatim: tr("{n} of {all} trips this week", ["n": "\(driven)", "all": "\(goal.trips)"]) + " | " + String(localized: "Bonus") + ": " + cash(goal.bonus)).font(.inter(14, .medium))
                ProgressBar(value: min(1, Double(driven) / Double(goal.trips)), color: Theme.accent)
            } else if !boss {
                Text(verbatim: none).font(.inter(14))
            }
            if boss {
                Actions {
                    Field("Trips a week") {
                        SelectField(options: among(Self.trips, goal.trips) { $0 == 0 ? none : "\($0)" }, selection: "\(goal.trips)", onChange: { act(["do": "target", "trips": Int($0) ?? 0, "bonus": goal.bonus]) })
                    }
                    Field("Bonus") {
                        SelectField(options: among(Self.bonuses, goal.bonus) { cash($0) }, selection: "\(goal.bonus)", onChange: { act(["do": "target", "trips": goal.trips, "bonus": Int($0) ?? 0]) }).disabled(goal.trips == 0)
                    }
                    Field("Drivers' share of the pay") {
                        SelectField(options: among(Self.shares, c.share ?? 35) { "\($0) %" }, selection: "\(c.share ?? 35)", onChange: { act(["do": "share", "percent": Int($0) ?? 35]) })
                    }
                }
                Text("It counts for shifts taken from now on.").font(.inter(12.5)).foregroundStyle(Theme.muted)
            }
        }
    }

    private var ranking: some View {
        let weeks = shared([String].self, "weeksOf", c.members.plain, told.today ?? "") ?? []
        let week = weeks.contains(asked) ? asked : weeks.first ?? ""
        let rows = shared([Ranked].self, "ranking", c.members.plain, week, by) ?? []
        return Block(title: "Ranking") {
            Text("The last eight weeks are kept.").font(.inter(12.5)).foregroundStyle(Theme.muted)
            Actions {
                SelectField(options: weeks.map { (value: $0, label: tr("Week from {day}", ["day": shortDay($0)])) }, selection: week, onChange: { asked = $0 }).accessibilityLabel("Week")
                Segmented(items: [("trips", "Trips"), ("metres", "Distance"), ("mark", "Mark")], selection: by) { by = $0 }
            }
            if rows.isEmpty { EmptyState(icon: "person.2.fill", text: "Nobody has driven this week.") }
            Rows(items: rows) { r in
                HStack(spacing: 12) {
                    Text(verbatim: "\(r.place)").font(.inter(15, .bold).monospacedDigit()).frame(width: 28)
                    VStack(alignment: .leading, spacing: 2) {
                        Text(verbatim: r.name).font(.inter(14, r.id == told.me ? .bold : .medium)).lineLimit(1)
                        Text(verbatim: "\(tr("Trips")): \(r.trips) | \(kilometres(r.metres / 1000)) | \(tr("Mark")): \(Int(r.mark.rounded()))").font(.inter(12.5)).foregroundStyle(Theme.muted)
                    }
                    Spacer(minLength: 0)
                    if r.bonus > 0 { Tag(text: "\(String(localized: "Bonus")): \(cash(r.bonus))", kind: .ok) }
                    Text(verbatim: cash(r.pay + r.bonus)).font(.inter(14, .semibold).monospacedDigit())
                }
                .accessibilityElement(children: .combine)
            }
        }
    }
}

/// The company's head: its picture, its name, a few words about it and its money.
struct SharedProfile: View {
    var id: String
    var c: SharedTold.Company
    var boss: Bool
    var act: @MainActor ([String: Any]) async -> Bool
    @Environment(LauncherStore.self) private var store
    @State private var logo: String?
    @State private var editing = false

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            HStack(spacing: 8) {
                if logo != nil || c.color?.isEmpty == false { CompanyLogo(logo: logo, color: c.color, size: 40) }
                Text(verbatim: c.name).font(.inter(20, .bold)).lineLimit(1).accessibilityAddTraits(.isHeader)
                if boss {
                    Button { editing = true } label: { Image(systemName: "pencil") }.buttonStyle(.launcher(.ghost, small: true)).help("About the company").accessibilityLabel("About the company")
                }
                if c.members.count > 1 { ReportName(company: id, name: c.name) }
                Spacer(minLength: 8)
                Text("Money").font(.inter(13)).foregroundStyle(Theme.muted)
                Text(verbatim: cash(c.money)).font(.inter(15, .bold).monospacedDigit())
            }
            if let about = c.about, !about.isEmpty {
                Text(verbatim: about).font(.inter(14)).foregroundStyle(Theme.text2).textSelection(.enabled).fixedSize(horizontal: false, vertical: true)
            }
        }
        .task(id: c.logo_no) {
            guard let no = c.logo_no, no > 0 else { return }
            if let now = await store.ask(String.self, "shared_company_logo", ["id": id]) { logo = now.isEmpty ? nil : now }
        }
        .sheet(isPresented: $editing) { ProfileEditor(c: c, logo: logo, act: act) }
    }
}

private struct ProfileEditor: View {
    var c: SharedTold.Company
    var logo: String?
    var act: @MainActor ([String: Any]) async -> Bool
    @Environment(LauncherStore.self) private var store
    @Environment(\.dismiss) private var dismiss
    @State private var about = ""
    @State private var color = Theme.accent

    var body: some View {
        CareerSheet(title: String(localized: "About the company")) {
            HStack(spacing: 16) {
                CompanyLogo(logo: logo, color: color.css, size: 88)
                VStack(alignment: .leading, spacing: 8) {
                    Button { CareerModel.shared.pickLogo(store) { send($0) } } label: { Label("Choose a picture...", systemImage: "photo") }.buttonStyle(.launcher(.plain, small: true))
                    if logo != nil { Button { send("") } label: { Label("Remove the picture", systemImage: "trash") }.buttonStyle(.launcher(.plain, small: true)) }
                }
            }
            ColorPicker("Colour", selection: $color, supportsOpacity: false)
            Field("Description") {
                TextField("Description", text: $about, axis: .vertical).textFieldStyle(.plain).font(.inter(14)).lineLimit(3...6)
                    .padding(.horizontal, 10).padding(.vertical, 8).fieldBackground()
                    .onChange(of: about) { if about.count > 300 { about = String(about.prefix(300)) } }
            }
        } foot: {
            Button("Save") { Task { if await act(["do": "profile", "about": about, "color": color.css]) { dismiss() } } }.buttonStyle(.primary)
        }
        .onAppear { (about, color) = (c.about ?? "", Color(css: c.color) ?? Theme.accent) }
    }

    private func send(_ png: String) { Task { _ = await act(["do": "logo", "logo": png]) } }
}

/// What a bus's drivers and the workshop wrote about it, behind a button.
struct Logbook: View {
    var id: String
    var told: SharedTold
    var c: SharedTold.Company
    var bus, name: String
    /// The newest note is shown beside the button, for whoever takes the bus.
    var newest = false
    var act: @MainActor ([String: Any]) async -> Bool
    @State private var open = false
    @State private var text = ""
    @State private var busy = false

    private var notes: [CompanyNote] { c.records?[bus]?.notes ?? [] }
    private var role: String { c.members.first { $0.id == told.me }?.role ?? "" }
    private func head(_ n: CompanyNote) -> String { "\(c.members.first { $0.id == n.by }?.name ?? String(localized: "Somebody who has left")) | \(shortDay(n.date))" }

    var body: some View {
        HStack(alignment: .firstTextBaseline, spacing: 8) {
            Button { open = true } label: { Label { Text(verbatim: notes.isEmpty ? "" : "\(notes.count)") } icon: { Image(systemName: "book.closed.fill") } }
                .buttonStyle(.launcher(.plain, small: true)).help("Logbook").accessibilityLabel("Logbook")
            if newest, let n = notes.first {
                Text(verbatim: "\(head(n)): \(n.text)").font(.inter(12.5)).foregroundStyle(Theme.text2).fixedSize(horizontal: false, vertical: true)
            }
        }
        .sheet(isPresented: $open) { book }
    }

    private var book: some View {
        CareerSheet(title: "\(String(localized: "Logbook")) | \(name)") {
            if role != "trainee" {
                TextField("What the next driver should know", text: $text, axis: .vertical).textFieldStyle(.plain).font(.inter(14)).lineLimit(2...5)
                    .padding(.horizontal, 10).padding(.vertical, 8).fieldBackground()
                    .onChange(of: text) { if text.count > 200 { text = String(text.prefix(200)) } }
                HStack {
                    Spacer()
                    Button("Write it down") { write() }.buttonStyle(.launcher(.primary, small: true)).disabled(busy || text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
                }
            }
            if notes.isEmpty { EmptyState(icon: "book.closed", text: "Nothing written about this bus yet.") }
            ForEach(notes) { n in
                HStack(alignment: .top, spacing: 8) {
                    VStack(alignment: .leading, spacing: 2) {
                        Text(verbatim: head(n)).font(.inter(12.5)).foregroundStyle(Theme.muted)
                        Text(verbatim: n.text).font(.inter(14)).textSelection(.enabled).fixedSize(horizontal: false, vertical: true)
                    }
                    Spacer(minLength: 0)
                    if n.by == told.me || sharedMay(role, "service") {
                        Button { Task { _ = await act(["do": "erase_on_bus", "bus": bus, "note": n.id]) } } label: { Image(systemName: "trash") }
                            .buttonStyle(.launcher(.ghost, small: true)).help("Delete").accessibilityLabel("Delete")
                    }
                    if n.by != told.me { ReportName(company: id, name: n.text, member: n.by) }
                }
            }
        } foot: {}
    }

    private func write() {
        busy = true
        Task {
            if await act(["do": "write_on_bus", "bus": bus, "text": text]) { text = "" }
            busy = false
        }
    }
}

/// Buses of the company that are not installed here: who made them, and their author's page.
struct MissingBuses: View {
    private struct Row: Identifiable {
        var model: CareerBusModel
        var id: String { model.bus.lowercased() }
    }

    var models: [CareerBusModel]
    @State private var leaving: String?

    var body: some View {
        let rows = Dictionary(models.map { ($0.bus.lowercased(), Row(model: $0)) }, uniquingKeysWith: { a, _ in a }).values.sorted { $0.model.name < $1.model.name }
        if !rows.isEmpty {
            VStack(alignment: .leading, spacing: 4) {
                Text(verbatim: tr("Buses of the company you have not installed: {names}", ["names": ""]))
                ForEach(rows) { r in
                    HStack(spacing: 8) {
                        Text(verbatim: "\(r.model.name) | \(whose(r.model))")
                        if let link = r.model.link, !link.isEmpty { Button("Open website") { leaving = link }.buttonStyle(.launcher(.ghost, small: true)) }
                    }
                }
            }
            .font(.inter(12.5)).foregroundStyle(Theme.muted)
            .confirm("Open the website?", item: $leaving) { link in
                Button("Open website") { Platform.openURL(link) }
            } message: { link in
                Text(verbatim: tr("Opens {site} in your browser. The website is not part of openOMSI.", ["site": URL(string: link)?.host() ?? link]))
            }
        }
    }

    private func whose(_ b: CareerBusModel) -> String {
        if let maker = b.maker, !maker.isEmpty { return tr("by {author}", ["author": maker]) }
        return "\(tr("Folder")): \(CareerModel.shared.model("folderOf", b.bus).string ?? "")"
    }
}

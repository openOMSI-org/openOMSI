import SwiftUI

/// The companies a player runs together with others, and the player's own devices
/// (`launcher/ui/js/pages/shared-companies.js`).
struct SharedPlayer: Decodable, Equatable, Sendable {
    struct Device: Decodable, Equatable, Identifiable, Sendable {
        var id, name: String
        var here: Bool
    }

    struct Joined: Decodable, Equatable, Identifiable, Sendable {
        var id, name: String
        var waiting: Bool
    }

    var me: String?
    var steam: Bool
    var devices: [Device]
    var companies: [Joined]
}

struct SharedTold: Decodable, Sendable {
    struct Person: Codable, Equatable, Identifiable, Sendable {
        var id, name, role: String
        var free: [Bool]?
        var weeks: [CompanyWeek]?
    }

    struct Line: Codable, Sendable { var map: String }

    /// Where members drive right now; `opening` while the first one loads the map.
    struct Room: Codable, Sendable {
        var map, host: String
        var players: Int
        var opening: Bool
    }

    struct BusRecord: Decodable, Sendable {
        var paint, plate, number: String
        var works: [String]
        var notes: [CompanyNote]?
    }

    struct Company: Decodable, Sendable {
        var name: String
        var money: Int
        var opened: String
        var firm: Firm
        var lines: [Line]
        var ledger: [CareerEntry]
        var board: [SharedDuty]
        var records: [String: BusRecord]?
        var members, waiting: [Person]
        var invitation: String
        var open: Bool
        var notes: [CompanyNote]?
        var events: [CompanyEvent]?
        var target: CompanyTarget?
        var share: Int?
        var about, color: String?
        var logo_no: Int?
    }

    var id: String?
    var me: String?
    var steam: [String]?
    var company: Company?
    var rooms: [Room]?
    var prices: CareerView.Prices?
    var today: String?
    /// With the start of a duty: the day to drive on, and the first of its trips still to drive.
    var drive_on: String?
    var next: Int?
    /// The company's bus it is driven with, in the player's depot meanwhile.
    var lent: String?
}

private struct SharedList: Decodable, Sendable { var open: Bool; var currencies: [String] }
private struct SharedCode: Decodable, Sendable { var code: String }

let roles = [("director", "Director"), ("dispatcher", "Planner"), ("workshop", "Mechanic"), ("driver", "Driver"), ("trainee", "Trainee")]

/// An invitation nobody can guess, of the letters of `newCode` in shared-company-model.js.
private func newCode() -> String { String((0..<16).map { _ in "abcdefghjkmnpqrstuvwxyz23456789".randomElement()! }) }

struct SharedCompanies: View {
    private enum Form: Identifiable {
        case found, join, code, restore
        var id: Self { self }
    }

    @Environment(LauncherStore.self) private var store
    @State private var open = false
    @State private var player: SharedPlayer?
    @State private var told: SharedTold?
    @State private var form: Form?
    @State private var forgetting = false
    @State private var code: String?
    @State private var fields = ["", "", ""]
    @State private var currencies: [String] = []
    @State private var currency = "EUR"
    @State private var file = ""
    @State private var busy = false

    var body: some View {
        VStack(alignment: .leading, spacing: 16) {
            if open {
                SharedNotices { id in Task { await pick(id) } }
                companies
                if let told, let c = told.company, let id = told.id {
                    SharedDetail(id: id, told: told, c: c, act: { await show("do", ["id": id, "act": $0]) }, ask: { await show("do", ["id": id, "act": $0]) ? self.told : nil }, onTold: { self.told = $0 }).id(id)
                }
                if let player { devices(player) }
            }
        }
        .task {
            let list = try? await offMain { try Bridge.api(SharedList.self, "shared_company_list") }
            (open, currencies) = (list?.open == true, list?.currencies ?? [])
            if open { await look() }
        }
        .task(id: told?.id) {
            while let id = told?.id, (try? await Task.sleep(for: .seconds(15))) != nil {
                if let now = try? await offMain({ try Bridge.api(SharedTold.self, "shared_company_look", ["id": id]) }), told?.id == id { told = now.company == nil ? nil : now }
            }
        }
        .sheet(item: $form) { sheet($0) }
        .sheet(isPresented: Binding(get: { code != nil }, set: { if !$0 { code = nil } })) { codeSheet }
    }

    private var companies: some View {
        Card("Companies with other players") {
            if let player {
                if player.companies.isEmpty {
                    EmptyState(icon: "person.2.fill", text: "Run a company together. It is there when you are not, and nobody has to host.")
                }
                ForEach(player.companies) { c in
                    ListItem(title: c.waiting ? String(localized: "Waiting for an answer") : c.name, icon: "building.2.fill", selected: c.id == told?.id) {
                        Task { await pick(c.id) }
                    } trailing: {
                        if c.waiting { Button("Cancel") { act(c.id, ["do": "leave"]) }.buttonStyle(.launcher(.plain, small: true)) }
                    }
                }
            } else {
                ProgressView().controlSize(.small)
            }
            Actions {
                Button("Found a company") { begin(.found) }.buttonStyle(.launcher(.primary, small: true))
                Button("Join a company") { begin(.join) }.buttonStyle(.launcher(.plain, small: true))
                Button("Import...") {
                    Platform.pick(folder: false) { url in
                        guard let url else { return }
                        file = Platform.importForInstall(url)
                        begin(.restore)
                    }
                }.buttonStyle(.launcher(.ghost, small: true))
            }
        }
    }

    private func devices(_ p: SharedPlayer) -> some View {
        Card("Your devices") {
            Text("Be the same player on several devices: with your Steam account, or with a code.").font(.inter(12.5)).foregroundStyle(Theme.muted)
            ForEach(p.devices) { d in SharedDevice(d: d) { run("remove_device", ["device": d.id]) } }
            Actions {
                if p.steam {
                    HStack(spacing: 8) { SteamLogo(); Text("Linked with your Steam account").font(.inter(12.5)) }.foregroundStyle(Theme.muted)
                } else if store.friends?.signed_in == true {
                    Button { run("steam") } label: { Label { Text("Link my Steam account") } icon: { SteamLogo() } }.buttonStyle(.launcher(.plain, small: true))
                }
                Button("Add a device") {
                    Task {
                        code = await store.ask(SharedCode.self, "shared_company_code")?.code
                        await look()
                    }
                }.buttonStyle(.launcher(.plain, small: true))
                Button("Type a code") { begin(.code) }.buttonStyle(.launcher(.ghost, small: true))
                if p.me != nil, p.companies.isEmpty {
                    Button("Delete my player") { forgetting = true }.buttonStyle(.launcher(.ghost, small: true))
                        .confirm("Delete my player", isPresented: $forgetting) {
                            Button("Delete", role: .destructive) { run("forget") }
                        } message: {
                            Text("The company service forgets your devices and your Steam link at once.")
                        }
                }
            }
        }
    }

    private var codeSheet: some View {
        VStack(alignment: .leading, spacing: 16) {
            Text("Add a device").font(.inter(18, .semibold))
            Text("Type this code on your other device, on the Companies page. It works once, for ten minutes.").font(.inter(14)).fixedSize(horizontal: false, vertical: true)
            Text(verbatim: code ?? "").font(.inter(28, .bold)).textSelection(.enabled).frame(maxWidth: .infinity)
            Notice(text: String(localized: "This code is for you alone: whoever types it becomes you."), kind: .warn)
            HStack { Spacer(); Button("Close") { code = nil }.buttonStyle(.primary) }
        }
        .padding(20).frame(minWidth: 320, idealWidth: 440).background(Theme.surface)
    }

    private func sheet(_ form: Form) -> some View {
        let (title, yes, labels): (LocalizedStringKey, LocalizedStringKey, [LocalizedStringKey]) = switch form {
        case .found: ("Found a company", "Create", ["Company name", "Depot name", "Your name"])
        case .join: ("Join a company", "Join", ["Invitation", "Your name"])
        case .code: ("Type a code", "Add this device", ["Code"])
        case .restore: ("Go on with a saved company", "Create", ["Your name"])
        }
        let ready = !busy && fields.prefix(labels.count).allSatisfy { !$0.trimmingCharacters(in: .whitespaces).isEmpty }
        return VStack(alignment: .leading, spacing: 16) {
            Text(title).font(.inter(18, .semibold))
            if form == .code { Text("Your other device shows it under Add a device.").font(.inter(14)).foregroundStyle(Theme.muted) }
            if form == .restore { Text("Its buses, lines and money come back in a new company. Its members are not in the file: invite them again.").font(.inter(14)).foregroundStyle(Theme.muted).fixedSize(horizontal: false, vertical: true) }
            ForEach(labels.indices, id: \.self) { i in
                Field(labels[i]) { InputField(prompt: "", text: $fields[i]) { if ready { send(form) } } }
            }
            if form == .found {
                Field("Currency") { SelectField(options: Money.names(currencies), selection: currency, onChange: { currency = $0 }) }
            }
            HStack(spacing: 8) {
                Spacer()
                Button("Cancel") { self.form = nil }.buttonStyle(.secondary)
                Button(yes) { send(form) }.buttonStyle(.primary).disabled(!ready)
            }
        }
        .padding(20).frame(minWidth: 320, idealWidth: 440).background(Theme.surface)
    }

    private func begin(_ f: Form) {
        let name = store.snapshot.config.profile
        fields = f == .found ? ["", "", name] : f == .join ? ["", name, ""] : f == .restore ? [name, "", ""] : ["", "", ""]
        form = f
    }

    private func send(_ f: Form) {
        busy = true
        Task {
            let done = switch f {
            case .found: await show("found", ["name": fields[0], "depot": fields[1], "player": fields[2], "currency": currency])
            case .join: await show("join", ["invitation": fields[0], "player": fields[1]])
            case .restore: await show("restore", ["path": file, "player": fields[0]])
            case .code: await player("device", ["code": fields[0]])
            }
            busy = false
            if done { form = nil }
        }
    }

    private func act(_ id: String, _ order: [String: Any]) {
        Task { await show("do", ["id": id, "act": order]) }
    }

    private func run(_ cmd: String, _ args: [String: Any] = [:]) {
        Task { await player(cmd, args) }
    }

    private func pick(_ id: String) async {
        if await show("look", ["id": id]) { await store.seen(company: id) }
    }

    private func look() async { await player("player") }

    @discardableResult private func player(_ cmd: String, _ args: [String: Any] = [:]) async -> Bool {
        guard let now = await store.ask(SharedPlayer.self, "shared_company_" + cmd, args) else { return false }
        player = now
        return true
    }

    @discardableResult private func show(_ cmd: String, _ args: [String: Any]) async -> Bool {
        let now = await store.ask(SharedTold.self, "shared_company_" + cmd, args)
        if let now { told = now.company == nil ? nil : now }
        await look()
        if let id = told?.id, player?.companies.contains(where: { $0.id == id }) == false { told = nil }
        return now != nil
    }
}

private struct SharedDevice: View {
    var d: SharedPlayer.Device
    var remove: () -> Void
    @State private var asking = false

    var body: some View {
        HStack(spacing: 8) {
            Text(verbatim: d.name).font(.inter(14, .medium))
            Spacer(minLength: 0)
            if d.here {
                Tag(text: "This device")
            } else {
                Button { asking = true } label: { Image(systemName: "trash") }.buttonStyle(.launcher(.ghost, small: true)).help("Remove")
                    .confirm("Remove this device?", isPresented: $asking) {
                        Button("Remove", role: .destructive, action: remove)
                    } message: {
                        Text("This device is no longer you in your companies. Your Steam sign-in ends on your other devices.")
                    }
            }
        }
    }
}

/// An e-mail to the project, which the player reads and sends.
struct ReportName: View {
    var company, name: String
    var member = ""
    @Environment(LauncherStore.self) private var store

    var body: some View {
        Button {
            Task {
                if await store.ask(Bool.self, "report_name", ["company": company, "name": name, "member": member]) != nil {
                    store.say(String(localized: "Your mail program opens. Read the message, complete it and send it."), error: false)
                }
            }
        } label: { Image(systemName: "exclamationmark.triangle") }.buttonStyle(.launcher(.ghost, small: true)).help("Report this name").accessibilityLabel("Report this name")
    }
}

private struct SharedDetail: View {
    var id: String
    var told: SharedTold
    var c: SharedTold.Company
    var act: @MainActor ([String: Any]) async -> Bool
    var ask: @MainActor ([String: Any]) async -> SharedTold?
    var onTold: (SharedTold) -> Void
    @Environment(LauncherStore.self) private var store
    @State private var m = CareerModel.shared
    @State private var tab = "board"
    @State private var map = ""
    @State private var busy = false

    var body: some View {
        let role = c.members.first { $0.id == told.me }?.role ?? ""
        let today = told.today ?? ""
        let _ = Money.count(in: told.prices)
        SharedProfile(id: id, c: c, boss: role == "director", act: act)
        if sharedMay(role, "plan"), m.model("officeOpen", ["opened": c.opened], today).bool != true { opening }
        Scroll(.horizontal) {
            Segmented(items: [("board", "Board"), ("news", "News"), ("results", "Results"), ("members", "Members"), ("accounts", "Accounts"), ("buses", "Buses"), ("staff", "Drivers"), ("lines", "Lines"), ("depots", "Depots")], selection: tab) { tab = $0 }
        }
        .scrollIndicators(.never)
        switch tab {
        case "board": SharedBoard(id: id, told: told, c: c, role: role, act: { send($0) }, ask: ask, onTold: onTold)
        case "news": SharedNews(id: id, told: told, c: c, role: role, act: act)
        case "results": SharedResults(told: told, c: c, boss: role == "director") { send($0) }
        case "members": SharedMembers(id: id, told: told, c: c) { send($0) }
        default:
            if let prices = told.prices {
                OfficeTab(tab: tab, desk: OfficeDesk(prices: prices, money: c.money, ledger: c.ledger, date: today, map: "", chapter: 6, shared: true, records: c.records ?? [:], out: { bus in
                    let duty = c.board.first { $0.state == "driving" && $0.bus == bus }
                    return duty.map { d in c.members.first { $0.id == d.member }?.name ?? "" }
                }, may: { sharedMay(role, $0) }, log: { Logbook(id: id, told: told, c: c, bus: $0.id, name: $0.model.name, act: act) }) { op, args in
                    guard case .object(let order) = m.model("orderOf", op, args) else { return false }
                    return await act(order.mapValues(\.any))
                }, f: c.firm)
            }
        }
    }

    private func send(_ order: [String: Any]) {
        Task { _ = await act(order) }
    }

    /// Once a week somebody brings the lines of a map and buses to buy.
    private var opening: some View {
        let usual = c.firm.contracts.first?.map ?? c.lines.first?.map ?? store.choice.map
        let maps = store.lists.maps.map(\.file)
        let file = map.isEmpty ? maps.first { store.mapTitle($0) == store.mapTitle(usual) } ?? maps.first ?? "" : map
        return Block(title: "Open the office for this week") {
            Text("The town offers the lines of this map, and dealers offer buses you have.").font(.inter(12.5)).foregroundStyle(Theme.muted)
            Actions {
                SelectField(options: store.mapOptions, selection: file, onChange: { map = $0 })
                Button("Open the office") {
                    busy = true
                    Task {
                        if let now = await store.ask(SharedTold.self, "shared_company_open_week", ["id": id, "map": file]) { onTold(now) }
                        busy = false
                    }
                }.buttonStyle(.primary).disabled(busy || file.isEmpty)
                if busy { ProgressView().controlSize(.small) }
            }
        }
    }
}

private struct SharedMembers: View {
    var id: String
    var told: SharedTold
    var c: SharedTold.Company
    var act: ([String: Any]) -> Void
    @State private var handing: SharedTold.Person?
    @State private var removing: SharedTold.Person?
    @State private var leaving = false
    @Environment(LauncherStore.self) private var store

    var body: some View {
        let mine = c.members.first { $0.id == told.me }?.role
        let boss = mine == "director"
        Card("Members") {
            ForEach(c.members) { m in
                person(m) {
                    if boss, m.id != told.me {
                        SelectField(options: roles.map { (value: $0.0, label: String(localized: String.LocalizationValue($0.1))) }, selection: m.role, onChange: { act(["do": "set_role", "member": m.id, "role": $0]) })
                            .frame(width: 150)
                        Button("Hand over") { handing = m }.buttonStyle(.launcher(.ghost, small: true))
                        Button { removing = m } label: { Image(systemName: "trash") }.buttonStyle(.launcher(.ghost, small: true)).help("Remove")
                    } else {
                        Tag(text: roles.first { $0.0 == m.role }?.1 ?? m.role)
                    }
                }
            }
        }
        .confirm("Hand over", item: $handing) { m in
            Button("Hand over", role: .destructive) { act(["do": "hand_over", "member": m.id]) }
        } message: { m in
            Text(tr("Hand the company over to {name}?", ["name": m.name]) + "\n" + String(localized: "You become a planner."))
        }
        .confirm("Remove", item: $removing) { m in
            Button("Remove", role: .destructive) { act(["do": "exclude", "member": m.id]) }
        } message: { m in
            Text(tr("Remove {name} from the company?", ["name": m.name]) + "\n" + String(localized: "The invitation stops working too."))
        }
        if !c.waiting.isEmpty {
            Card("Requests to join", actions: c.waiting.count > 1 ? AnyView(Button("Decline all") { act(["do": "refuse_all"]) }.buttonStyle(.launcher(.ghost, small: true))) : nil) {
                ForEach(c.waiting) { m in
                    person(m) {
                        Button("Accept") { act(["do": "accept", "member": m.id, "role": "driver"]) }.buttonStyle(.launcher(.primary, small: true))
                        Button("Decline") { act(["do": "refuse", "member": m.id]) }.buttonStyle(.launcher(.plain, small: true))
                    }
                }
            }
        }
        if boss {
            let invitation = c.invitation.isEmpty ? (c.open ? id : "") : "\(id)-\(c.invitation)"
            Card("Invitation") {
                if !invitation.isEmpty { Text(verbatim: invitation).font(.inter(14, .semibold)).textSelection(.enabled) }
                HStack(spacing: 8) {
                    if !invitation.isEmpty { Button("Copy") { copyText(invitation) }.buttonStyle(.launcher(.plain, small: true)) }
                    Button("New invitation") { act(["do": "invite", "code": newCode()]) }.buttonStyle(.launcher(c.invitation.isEmpty ? .primary : .ghost, small: true))
                }
                ToggleRow(label: "Anybody can ask to join", help: "A director or a planner answers each request.", isOn: c.open) { act(["do": "open", "open": $0]) }
            }
        }
        HStack {
            if boss { Button("Export the company...") { export() }.buttonStyle(.secondary) }
            Spacer()
            Button("Leave the company") { leaving = true }.buttonStyle(.destructive)
                .confirm("Leave the company?", isPresented: $leaving) {
                    Button("Leave", role: .destructive) { act(["do": "leave"]) }
                } message: {
                    Text(c.members.count > 1 ? "You need a new invitation to come back." : "You are the last member: the company is deleted.")
                }
        }
    }

    private func export() {
        Platform.pick(folder: true) { url in
            guard let url else { return }
            Task {
                let folder = Platform.importForInstall(url)
                defer { url.stopAccessingSecurityScopedResource() }
                if let file = await store.ask(String.self, "shared_company_save", ["id": id, "folder": folder]) { store.say(tr("Saved as {file}", ["file": file]), error: false) }
            }
        }
    }

    private func person(_ p: SharedTold.Person, @ViewBuilder _ actions: () -> some View) -> some View {
        HStack(spacing: 8) {
            Avatar(name: p.name)
            Text(verbatim: p.name).font(.inter(14, .medium)).lineLimit(1)
            if told.steam?.contains(p.id) == true { SteamLogo(size: 14).foregroundStyle(Theme.muted) }
            Spacer(minLength: 0)
            actions()
            if p.id != told.me { ReportName(company: id, name: p.name, member: p.id) }
        }
    }
}

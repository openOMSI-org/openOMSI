import SwiftUI

private struct RoomEntered: Decodable, Sendable {
    var code, opening: String?
}

private struct Rooms: Decodable, Sendable { var goes_on: Bool? }

private let goesOnTitle: LocalizedStringKey = "My game may go on with the room"
private let goesOnText: LocalizedStringKey = "When whoever hosts leaves, another player's game goes on with it. For that, the other players in the room are told your game's internet address."

private struct RoomMap: Codable, Identifiable {
    var file: String
    var room: SharedTold.Room?
    var id: String { file }
}

/// The board of a company with several players (`launcher/ui/js/pages/shared-board.js`): who
/// drives which trip, and when each can drive.
struct SharedDuty: Codable, Equatable, Identifiable, Sendable {
    var id, date, member, state: String
    var shift: CareerShift
    var pay: Int
    var bus: String
    var offered: Bool?
    var weekly: String?
}

private struct BoardRow: Codable, Identifiable {
    var shift: CareerShift
    var duty: SharedDuty?
    var id: String { duty?.id ?? "\(shift.tour)|\(shift.first)" }
}

private struct OnDuty: Decodable, Equatable, Sendable { var company, duty: String; var driven: Int }

private func states(_ s: String) -> (String, Tag.Kind) {
    switch s {
    case "driving": ("On the road", .warn)
    case "done": ("Driven", .ok)
    case "missed": ("Missed", .danger)
    default: ("Reserved", .plain)
    }
}

private func dayName(_ iso: String) -> String { careerDay(iso).formatted(.dateTime.weekday(.wide).day().month(.abbreviated)) }

@MainActor func shared<T: Decodable>(_ type: T.Type, _ name: String, _ args: Any...) -> T? {
    (try? JSONEncoder().encode(CareerModel.shared.model(name, with: args))).flatMap { try? JSONDecoder().decode(T.self, from: $0) }
}

private struct TripRow<Content: View>: View {
    var shift: CareerShift
    @ViewBuilder var actions: Content

    var body: some View {
        Actions {
            HStack(spacing: 12) {
                LineSign(line: shift.line)
                VStack(alignment: .leading, spacing: 3) {
                    Text(verbatim: "\(hhmm(shift.start)) - \(hhmm(shift.end)) | \(shift.from) - \(shift.to)").font(.inter(14, .medium)).lineLimit(1)
                    Text(verbatim: tr(shift.trips == 1 ? "1 trip, {km} km" : "{n} trips, {km} km", ["n": "\(shift.trips)", "km": "\(Int(shift.km.rounded()))"])).font(.inter(12.5)).foregroundStyle(Theme.muted)
                }
            }
            Spacer(minLength: 0)
            Actions { actions }
        }
    }
}

/// "I have 20 minutes": what is free, leaves next and is over by then.
private struct Quick: View {
    var id: String
    var disabled: Bool
    var drive: (CareerShift) -> Void
    @Environment(LauncherStore.self) private var store
    @State private var minutes = "20"
    @State private var found: [CareerShift]?

    var body: some View {
        CareerSheet(title: String(localized: "I have a little time")) {
            SelectField(options: ["10", "20", "30", "45"].map { (value: $0, label: tr("{n} minutes", ["n": $0])) }, selection: minutes, onChange: { minutes = $0 })
            if let found {
                if found.isEmpty { EmptyState(icon: "calendar", text: "No free trip of the company is that short today.") }
                ForEach(Array(found.enumerated()), id: \.offset) { _, s in
                    TripRow(shift: s) {
                        Text(verbatim: store.mapTitle(s.map)).font(.inter(12.5)).foregroundStyle(Theme.muted)
                        Button("Drive") { drive(s) }.buttonStyle(.launcher(.primary, small: true)).disabled(disabled)
                    }
                }
            } else {
                ProgressView().controlSize(.small)
            }
        } foot: {}
        .task(id: minutes) {
            found = nil
            let now = Calendar.current.dateComponents([.hour, .minute], from: .now)
            let all = await store.ask([CareerShift].self, "shared_company_quick", ["id": id, "minutes": Int(minutes) ?? 20, "now": (now.hour ?? 0) * 3600 + (now.minute ?? 0) * 60])
            if !Task.isCancelled { found = all ?? [] }
        }
    }
}

struct SharedBoard: View {
    var id: String
    var told: SharedTold
    var c: SharedTold.Company
    var role: String
    var act: ([String: Any]) -> Void
    var ask: @MainActor ([String: Any]) async -> SharedTold?
    var onTold: (SharedTold) -> Void
    @Environment(LauncherStore.self) private var store
    @State private var m = CareerModel.shared
    @State private var quick = false
    @State private var on: OnDuty?
    @State private var busy = false
    /// The company's bus to take; empty for one of the player's own, nil for the first there is.
    @State private var wanted: String?
    @State private var day = ""
    @State private var contract = ""
    @State private var minutes = "60"
    /// Whether this game may host the room when its host leaves; nil before the player was asked.
    @State private var goesOn: Bool?
    /// What goes on once that question is answered.
    @State private var asking: Waiting?
    @State private var read: (asked: String, shifts: [CareerShift], error: String?) = ("", [], nil)

    private struct Waiting { var then: () async -> Void }

    private var today: String { told.today ?? "" }
    private var date: String { max(day, today) }

    var body: some View {
        together
            .task { goesOn = (try? await offMain { try Bridge.api(Rooms.self, "shared_company_list") })?.goes_on }
            .confirm(goesOnTitle, item: $asking) { w in
                Button("Yes") { answer(true, w) }
                Button("No") { answer(false, w) }
            } message: { _ in Text(goesOnText) }
        mine
            .background { GameWatch() }
            .task(id: "\(c.board.map { "\($0.id)\($0.state)" }) \(m.running)") {
                on = (try? await offMain { try Bridge.api(OnDuty?.self, "shared_company_on_duty") }) ?? nil
            }
        offered
        plan
        free
    }

    // --- the room ------------------------------------------------------------------------

    private func name(_ member: String) -> String { c.members.first { $0.id == member }?.name ?? "" }
    private func opening(_ member: String) -> String { tr("{name} is opening this map. Try again in a minute.", ["name": name(member)]) }

    private var together: some View {
        let company: [String: Any] = ["firm": c.firm.plain, "lines": c.lines.plain]
        let maps = shared([RoomMap].self, "roomMaps", company, (told.rooms ?? []).plain, store.lists.maps.map(\.file)) ?? []
        return Group {
            if !maps.isEmpty {
                Block(title: "Drive together") {
                    Text("Whoever opens the company's map finds the others there. When one leaves, the rest drive on.").font(.inter(12.5)).foregroundStyle(Theme.muted)
                    Button { store.picker = .bus } label: { Label { ChosenBus() } icon: { Image(systemName: "bus.fill") } }.buttonStyle(.launcher(.plain, small: true))
                    Rows(items: maps) { x in
                        Actions {
                            VStack(alignment: .leading, spacing: 2) {
                                Text(verbatim: store.mapTitle(x.file)).font(.inter(14, .medium)).lineLimit(1)
                                if let r = x.room {
                                    Text(verbatim: r.opening ? opening(r.host) : tr("Players") + ": \(r.players)").font(.inter(12.5)).foregroundStyle(Theme.muted)
                                }
                            }
                            Spacer(minLength: 8)
                            Button(x.room == nil ? "Open the company's map" : "Join") { inRoom { await enter(x.file) } }
                                .buttonStyle(.launcher(x.room == nil ? .plain : .primary, small: true)).disabled(busy || m.running || store.lists.vehicles.isEmpty)
                        }
                    }
                    if let goesOn {
                        ToggleRow(label: goesOnTitle, help: goesOnText, isOn: goesOn) { on in Task { await keep(on) } }
                    }
                }
            }
        }
    }

    private func keep(_ on: Bool) async {
        if let now = await store.ask(Bool.self, "shared_company_goes_on", ["on": on]) { goesOn = now }
    }

    private func answer(_ on: Bool, _ w: Waiting) {
        once {
            await keep(on)
            await w.then()
        }
    }

    /// Into a room: the first time, the player is asked what their game may do there.
    private func inRoom(_ f: @escaping () async -> Void) {
        if goesOn == nil { asking = Waiting(then: f) } else { once(f) }
    }

    /// Opens the company's room on a map, or joins it; nil while somebody else opens it.
    private func room(_ map: String) async -> [String: String]? {
        guard let r = await store.ask(RoomEntered.self, "shared_company_enter", ["id": id, "map": map]) else { return nil }
        if let host = r.opening {
            store.say(opening(host), error: true)
            return nil
        }
        return ["lan": r.code.map { "join:\($0)" } ?? "host", "company_room": id]
    }

    private func enter(_ map: String) async {
        guard store.bus != nil else { return store.say(String(localized: "Choose a bus"), error: true) }
        guard let room = await room(map) else { return }
        store.act("lan", ["mode": "off"])
        store.act("select_map", ["file": map])
        store.act("entry", ["entry": -1])
        _ = store.start(duty: (["line": NSNull(), "tour": NSNull(), "trip": NSNull(), "whole_tour": false] as [String: Any]).merging(room) { $1 })
    }

    // --- one's own shifts ----------------------------------------------------------------

    private var home: [FirmBus] { shared([FirmBus].self, "busesAtHome", c.firm.plain, c.board.plain, today) ?? [] }
    private var freeBuses: [FirmBus] { home.filter { store.vehicle($0.model.bus) != nil } }
    /// The shift on the road keeps its bus.
    private var out: SharedDuty? { c.board.first { $0.state == "driving" && $0.member == told.me } }
    private var bus: String {
        if let out { return out.bus }
        let free = freeBuses
        return wanted.flatMap { w in w.isEmpty || free.contains { $0.id == w } ? w : nil } ?? free.first?.id ?? ""
    }

    private func title(_ b: FirmBus) -> String { [b.model.name, c.records?[b.id]?.number ?? ""].filter { !$0.isEmpty }.joined(separator: " | ") }

    private var mine: some View {
        let duties = shared([SharedDuty].self, "openDuties", c.board.plain, told.me ?? "") ?? []
        let missing = store.lists.vehicles.isEmpty ? [] : home.filter { store.vehicle($0.model.bus) == nil }
        return Block(title: "Your shifts") {
            if out == nil, !c.firm.contracts.isEmpty {
                Button { quick = true } label: { Label("I have a little time", systemImage: "clock") }.buttonStyle(.launcher(.plain, small: true)).disabled(busy || m.running || store.lists.vehicles.isEmpty)
                    .sheet(isPresented: $quick) { Quick(id: id, disabled: busy) { s in once { await driveNow(s) } } }
            }
            if duties.isEmpty {
                EmptyState(icon: "calendar", text: "Nothing planned. Take a trip on the board below.")
            } else {
                Actions {
                    if out == nil, !freeBuses.isEmpty {
                        SelectField(options: freeBuses.map { (value: $0.id, label: title($0)) } + [(value: "", label: String(localized: "A bus of my own"))], selection: bus, onChange: { wanted = $0 }).frame(maxWidth: 320)
                    }
                    if bus.isEmpty {
                        Button { store.picker = .bus } label: { Label { ChosenBus() } icon: { Image(systemName: "bus.fill") } }.buttonStyle(.launcher(.plain, small: true))
                    }
                }
                if let b = c.firm.buses.first(where: { $0.id == bus }) {
                    Logbook(id: id, told: told, c: c, bus: b.id, name: title(b), newest: true) { await ask($0) != nil }
                }
                MissingBuses(models: missing.map(\.model))
            }
            Rows(items: duties) { d in
                let driven = on?.company == id && on?.duty == d.id ? on?.driven ?? 0 : 0
                TripRow(shift: d.shift) {
                    Tag(text: dayName(d.date))
                    if let b = c.firm.buses.first(where: { $0.id == d.bus }) { Tag(text: title(b)) }
                    if d.state == "driving" {
                        Text(verbatim: driven > 0 ? tr("{n} of {all} trips driven", ["n": "\(driven)", "all": "\(d.shift.trips)"]) : tr(m.running ? "On the road" : "No trip finished yet.")).font(.inter(12.5)).foregroundStyle(Theme.muted)
                    }
                    if driven > 0 {
                        Button("End the shift") { once { if let now = await store.ask(SharedTold.self, "shared_company_end_duty") { onTold(now) } } }
                            .buttonStyle(.launcher(.primary, small: true)).disabled(busy || m.running).help("The company and you are paid for the trips you have driven")
                    }
                    if driven < d.shift.trips {
                        Button(d.state == "driving" ? "Drive on" : "Drive") { once { await drive(d) } }
                            .buttonStyle(.launcher(driven > 0 ? .plain : .primary, small: true)).disabled(busy || m.running || store.lists.vehicles.isEmpty)
                        Button("With the others") { inRoom { await drive(d, together: true) } }
                            .buttonStyle(.launcher(.plain, small: true)).disabled(busy || m.running || store.lists.vehicles.isEmpty)
                            .help("In the company's room on this map. The clock is that of whoever opened it.")
                    }
                    if d.offered == true { Tag(text: "Looking for somebody else", kind: .warn) }
                    if d.state == "reserved", c.members.count > 1 {
                        Button(d.offered == true ? "I can drive it after all" : "I cannot drive this one") { act(["do": "offer_duty", "duty": d.id, "on": d.offered != true]) }
                            .buttonStyle(.launcher(.ghost, small: true)).help("The others are asked who takes it. It stays yours until somebody does.")
                    }
                    if let w = d.weekly, !w.isEmpty {
                        Button("No longer each week") { act(["do": "end_weekly", "weekly": w]) }.buttonStyle(.launcher(.ghost, small: true)).help("What is on the board already stays there.")
                    } else {
                        Button("Each week") { act(["do": "each_week", "duty": d.id]) }.buttonStyle(.launcher(.ghost, small: true)).help("The same shift on this day of every week, two weeks ahead")
                    }
                    if driven == 0 {
                        Button("Put the shift back") { act(["do": "drop_duty", "duty": d.id]) }.buttonStyle(.launcher(.ghost, small: true)).disabled(busy || m.running)
                    }
                }
            }
        }
    }

    private func driveNow(_ s: CareerShift) async {
        guard !bus.isEmpty || store.bus != nil else { return store.say(String(localized: "Choose a bus"), error: true) }
        guard let now = await ask(["do": "take_duty", "member": told.me ?? "", "date": today, "shift": s.plain]) else { return }
        let taken = now.company?.board.first { $0.member == told.me && $0.state == "reserved" && $0.date == today && $0.shift.map == s.map && $0.shift.tour == s.tour && $0.shift.first == s.first }
        guard let taken else { return }
        quick = false
        await drive(taken)
    }

    private func drive(_ d: SharedDuty, together: Bool = false) async {
        guard !d.bus.isEmpty || !bus.isEmpty || store.bus != nil else { return store.say(String(localized: "Choose a bus"), error: true) }
        guard let now = await store.ask(SharedTold.self, "shared_company_start_duty", ["id": id, "duty": d.id, "bus": bus]) else { return }
        onTold(now)
        guard let room = together ? await room(d.shift.map) : [:] else { return }
        m.driveShared(store, d.shift, now.drive_on ?? d.date, done: min(now.next ?? 0, d.shift.trips - 1), lent: now.lent ?? "", room: room)
    }

    private func once(_ f: @escaping () async -> Void) {
        busy = true
        Task {
            await f()
            busy = false
        }
    }

    // --- everybody's ---------------------------------------------------------------------

    private var offered: some View {
        let duties = shared([SharedDuty].self, "offeredDuties", c.board.plain, told.me ?? "") ?? []
        return Group {
            if !duties.isEmpty {
                Block(title: "Who takes these shifts?") {
                    Text("Their drivers cannot drive them.").font(.inter(12.5)).foregroundStyle(Theme.muted)
                    Rows(items: duties) { d in
                        TripRow(shift: d.shift) {
                            Tag(text: dayName(d.date))
                            Text(verbatim: name(d.member)).font(.inter(14, .semibold)).lineLimit(1)
                            Button("Take it over") { act(["do": "take_over", "duty": d.id]) }.buttonStyle(.launcher(.primary, small: true))
                        }
                    }
                }
            }
        }
    }

    private var plan: some View {
        Block(title: "Who drives what") {
            if let x = c.firm.contracts.first(where: { $0.id == contract }) ?? c.firm.contracts.first {
                let asked = "\(x.map)|\(x.line)|\(date)|\(minutes)"
                Actions {
                    Field("Day") {
                        SelectField(options: (0 ..< 15).map { m.model("daysAfter", today, $0).string ?? today }.map { (value: $0, label: dayName($0)) }, selection: date, onChange: { day = $0 })
                    }
                    Field("Line") {
                        SelectField(options: c.firm.contracts.map { (value: $0.id, label: "\($0.line) | \(store.mapTitle($0.map))") }, selection: x.id, onChange: { contract = $0 })
                    }
                    Field("Length of a shift") {
                        SelectField(options: shiftLengths.map { (value: $0.value, label: String(localized: $0.label)) }, selection: minutes, onChange: { minutes = $0 })
                    }
                }
                .task(id: asked) { await look(x, asked) }
                if read.asked != asked {
                    ProgressView().controlSize(.small)
                } else {
                    let rows = shared([BoardRow].self, "boardRows", read.shifts.plain, c.board.plain, date, x.plain) ?? []
                    if let e = read.error { Notice(text: tr(e), kind: .warn) } else if rows.isEmpty { EmptyState(icon: "calendar", text: "This line does not run that day.") }
                    Rows(items: rows) { row($0) }
                }
            } else {
                EmptyState(icon: "point.topleft.down.to.point.bottomright.curvepath.fill", text: "The company serves no line yet. A director signs the first one under Lines.")
            }
        }
    }

    private func look(_ x: FirmContract, _ asked: String) async {
        let (map, line, date, length) = (x.map, x.line, date, Int(minutes) ?? 60)
        do {
            let shifts = try await offMain { try Bridge.api([CareerShift].self, "shared_company_shifts", ["map": map, "line": line, "date": date, "minutes": length]) }
            if !Task.isCancelled { read = (asked, shifts, nil) }
        } catch {
            if !Task.isCancelled { read = (asked, [], error.localizedDescription) }
        }
    }

    private func row(_ r: BoardRow) -> some View {
        let plans = sharedMay(role, "plan")
        return TripRow(shift: r.shift) {
            if let d = r.duty {
                Text(verbatim: c.members.first { $0.id == d.member }?.name ?? String(localized: "Somebody who has left")).font(.inter(14, .semibold)).lineLimit(1)
                if d.pay > 0 { Text(verbatim: cash(d.pay)).font(.inter(13).monospacedDigit()).foregroundStyle(Theme.muted) }
                Tag(text: states(d.state).0, kind: states(d.state).1)
                if plans, d.member != told.me, ["reserved", "driving"].contains(d.state) {
                    Button("Take it back") { act(["do": "drop_duty", "duty": d.id]) }.buttonStyle(.launcher(.ghost, small: true))
                }
            } else {
                let others = c.members.filter { $0.id != told.me }
                if plans, !others.isEmpty {
                    SelectField(options: others.map { (value: $0.id, label: isFree($0) ? tr("{name} (free)", ["name": $0.name]) : $0.name) }, selection: "", onChange: { take(r.shift, $0) }, placeholder: "Give it to…").frame(width: 170)
                }
                Button("Take it") { take(r.shift, told.me ?? "") }.buttonStyle(.launcher(.primary, small: true))
            }
        }
    }

    private func isFree(_ p: SharedTold.Person) -> Bool {
        let k = m.model("weekdayOf", date).int ?? 0
        return p.free?.indices.contains(k) == true && p.free?[k] == true
    }

    private func take(_ shift: CareerShift, _ member: String) {
        act(["do": "take_duty", "member": member, "date": date, "shift": shift.plain])
    }

    // --- the days ------------------------------------------------------------------------

    private var free: some View {
        // (2024 began on a Monday)
        let days = (1 ... 7).map { careerDay("2024-01-0\($0)") }
        return Block(title: "Who can drive when") {
            Text("Press the days you can drive, so that others can plan with you.").font(.inter(12.5)).foregroundStyle(Theme.muted)
            Grid(horizontalSpacing: 6, verticalSpacing: 6) {
                GridRow {
                    Color.clear.frame(height: 1)
                    ForEach(days, id: \.self) { Text($0, format: .dateTime.weekday(.abbreviated)).font(.inter(12)).foregroundStyle(Theme.muted).lineLimit(1).minimumScaleFactor(0.7) }
                }
                ForEach(c.members) { p in
                    let own = (0 ..< 7).map { p.free?.indices.contains($0) == true && p.free?[$0] == true }
                    GridRow {
                        Text(verbatim: p.name).font(.inter(14, .medium)).lineLimit(1).frame(maxWidth: .infinity, alignment: .leading)
                        ForEach(0 ..< 7, id: \.self) { k in
                            if p.id == told.me {
                                Button { act(["do": "free", "days": own.enumerated().map { $0.element != ($0.offset == k) }]) } label: { cell(own[k], mine: true) }
                                    .buttonStyle(.plain).accessibilityLabel(Text(days[k], format: .dateTime.weekday(.wide))).accessibilityAddTraits(own[k] ? .isSelected : [])
                            } else {
                                cell(own[k], mine: false).accessibilityElement().accessibilityLabel(Text(days[k], format: .dateTime.weekday(.wide))).accessibilityHidden(!own[k])
                            }
                        }
                    }
                }
            }
        }
    }

    private func cell(_ on: Bool, mine: Bool) -> some View {
        let shape = RoundedRectangle(cornerRadius: 4, style: .continuous)
        return Image(systemName: "checkmark").font(.system(size: 12, weight: .bold)).foregroundStyle(Theme.ok).opacity(on ? 1 : 0)
            .frame(minWidth: 26, maxWidth: 52, minHeight: 30).background(on ? Theme.ok.opacity(0.14) : Theme.surface2, in: shape)
            .overlay { if mine { shape.strokeBorder(Theme.surface4) } }
            .contentShape(shape)
    }
}

@MainActor func sharedMay(_ role: String, _ what: String) -> Bool { CareerModel.shared.model("roleMay", role, what).bool ?? false }

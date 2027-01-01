import SwiftUI

/// The office of a career's company (`launcher/ui/js/pages/career-office.js`): its accounts, its
/// buses, its drivers, its lines and its depots.
struct Office: View {
    var v: CareerView
    var f: Firm
    @Environment(LauncherStore.self) private var store
    @State private var m = CareerModel.shared

    var body: some View {
        let company = m.companies.first { $0.id == f.company }
        Actions {
            HStack(spacing: 14) {
                CompanyLogo(logo: company?.logo, color: company?.color, size: 56)
                VStack(alignment: .leading, spacing: 2) {
                    Text(verbatim: company?.name ?? String(localized: "Your company")).font(.inter(22, .bold)).lineLimit(1).accessibilityAddTraits(.isHeader)
                    Text(verbatim: tr("Since {date}", ["date": shortDate(f.founded)])).font(.inter(13)).foregroundStyle(Theme.muted)
                }
            }
            Spacer(minLength: 0)
            Gauge(label: "Image", value: f.image).frame(width: 240)
            Button {
                m.company = f.company
                store.show(.companies)
            } label: { Label("Name, colour and logo", systemImage: "pencil") }.buttonStyle(.secondary)
        }
        Scroll(.horizontal) {
            Segmented(items: [("accounts", "Accounts"), ("buses", "Buses"), ("staff", "Drivers"), ("lines", "Lines"), ("depots", "Depots")], selection: m.office) { m.office = $0 }
        }
        .scrollIndicators(.never)
        .task { m.loadCompanies(store) }
        let c = v.career
        OfficeTab(tab: m.office, desk: OfficeDesk(prices: v.prices, money: c.money, ledger: c.ledger, date: c.date, map: c.map, chapter: c.chapter) { await m.act(store, $0, $1) != nil }, f: f)
    }
}

/// What the tabs of an office show, how they do things and what the player may do.
struct OfficeDesk {
    var prices: CareerView.Prices
    var money: Int
    var ledger: [CareerEntry]
    var date: String
    var map: String
    var chapter: Int
    var shared = false
    var records: [String: SharedTold.BusRecord] = [:]
    /// Who drives a bus of a shared company now.
    var out: (String) -> String? = { _ in nil }
    var may: (String) -> Bool = { _ in true }
    /// The logbook of a bus of a shared company.
    var log: ((FirmBus) -> Logbook)?
    var act: @MainActor (String, [String: Any]) async -> Bool
}

struct OfficeTab: View {
    var tab: String
    var desk: OfficeDesk
    var f: Firm

    var body: some View {
        switch tab {
        case "buses": Buses(desk: desk, f: f)
        case "staff": Staff(desk: desk, f: f)
        case "lines": Lines(desk: desk, f: f)
        case "depots": Depots(desk: desk, f: f)
        default: Accounts(desk: desk, f: f)
        }
    }
}

struct CompanyLogo: View {
    var logo: String?
    var color: String?
    var size: CGFloat

    var body: some View {
        RoundedRectangle(cornerRadius: Theme.radiusSm, style: .continuous).fill(Theme.surface2)
            .overlay {
                if let logo, let data = Data(base64Encoded: logo), let image = CGImage.of(data) {
                    Image(decorative: image, scale: 1).resizable().scaledToFit()
                } else {
                    Image(systemName: "building.2.fill").font(.system(size: size * 0.36)).foregroundStyle(Color(css: color) ?? Theme.muted)
                }
            }
            .clipShape(RoundedRectangle(cornerRadius: Theme.radiusSm, style: .continuous))
            .frame(width: size, height: size)
            .accessibilityHidden(true)
    }
}

/// One line of the office: what it is, how it stands, what can be done.
private struct OfficeRow<A: View, B: View, C: View>: View {
    @ViewBuilder var what: A
    @ViewBuilder var state: B
    @ViewBuilder var todo: C
    @Environment(\.wide) private var wide

    var body: some View {
        if wide {
            HStack(spacing: 28) {
                VStack(alignment: .leading, spacing: 3) { what }.frame(maxWidth: .infinity, alignment: .leading)
                VStack(alignment: .leading, spacing: 6) { state }.frame(maxWidth: .infinity, alignment: .leading)
                VStack(alignment: .trailing, spacing: 8) { todo }.frame(minWidth: 380, maxWidth: .infinity, alignment: .trailing)
            }
        } else {
            VStack(alignment: .leading, spacing: 10) {
                VStack(alignment: .leading, spacing: 3) { what }
                VStack(alignment: .leading, spacing: 6) { state }
                VStack(alignment: .leading, spacing: 8) { todo }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
        }
    }
}

private struct Small: View {
    var parts: [String?]
    var color = Theme.muted
    var body: some View {
        Text(verbatim: parts.compactMap { $0 }.filter { !$0.isEmpty }.joined(separator: " | ")).font(.inter(12.5)).foregroundStyle(color).fixedSize(horizontal: false, vertical: true)
    }
}

func kilometres(_ n: Double) -> String { "\(Int(n.rounded()).formatted()) km" }

/// A question before something that cannot be undone.
private struct Asked: Identifiable {
    var title: LocalizedStringKey
    var text: String
    var yes: LocalizedStringKey
    var op: String
    var id: String
}

private struct Asks: ViewModifier {
    @Binding var asked: Asked?
    var desk: OfficeDesk

    func body(content: Content) -> some View {
        content.confirm(asked?.title ?? "", item: $asked) { a in
            Button(a.yes, role: .destructive) { Task { _ = await desk.act(a.op, ["id": a.id]) } }
        } message: { a in
            Text(verbatim: a.text)
        }
    }
}

// --- the accounts ------------------------------------------------------------------------------

private struct Accounts: View {
    var desk: OfficeDesk
    var f: Firm
    @Environment(LauncherStore.self) private var store
    @State private var m = CareerModel.shared

    var body: some View {
        let step = min(5000, desk.prices.credit)
        Columns {
            Block(title: "This week") {
                side("Income", f.week.income, 1)
                side("Expenses", f.week.costs, -1)
                bars
            }
        } right: {
            Block(title: "Bank") {
                line("Loan", f.loan)
                line("The bank would still lend", desk.prices.credit)
                if desk.may("currency") {
                    Field("Currency", help: String(localized: "Only the way amounts are shown changes. The rate is the game's own and never moves.")) {
                        SelectField(options: Money.names(desk.prices.currencies), selection: desk.prices.currency, onChange: { code in Task { _ = await desk.act("currency", ["code": code]) } })
                    }
                }
                if desk.may("borrow") {
                    Actions {
                        Button(tr("Borrow {money}", ["money": cash(step)])) { Task { _ = await desk.act("borrow", ["amount": step]) } }.buttonStyle(.secondary).disabled(step <= 0)
                        Button("Give back") { Task { _ = await desk.act("borrow", ["amount": -min(5000, f.loan)]) } }.buttonStyle(.secondary).disabled(f.loan == 0 || desk.money <= 0)
                    }
                }
            }
            Block(title: "Last entries") { Entries(list: Array(desk.ledger.prefix(10))) }
        }
    }

    private func line(_ label: LocalizedStringKey, _ n: Int) -> some View {
        HStack {
            Text(label)
            Spacer(minLength: 8)
            Text(verbatim: cash(n)).font(.inter(14, .bold).monospacedDigit())
        }
        .accessibilityElement(children: .combine)
    }

    private func side(_ title: LocalizedStringKey, _ all: [String: Int], _ sign: Int) -> some View {
        VStack(alignment: .leading, spacing: 8) {
            Text(title).font(.inter(12.5)).foregroundStyle(Theme.muted)
            if all.isEmpty { Text(verbatim: "-").foregroundStyle(Theme.muted) }
            Entries(list: all.sorted { $0.key < $1.key }.map { CareerEntry(kind: $0.key, amount: sign * $0.value) })
        }
    }

    private var bars: some View {
        let weeks = m.model("weekBars", ([f.week] + f.weeks).plain).list
        return HStack(spacing: 6) {
            ForEach(weeks.indices, id: \.self) { i in
                let part = weeks[i]["part"]?.double ?? 0
                VStack(spacing: 0) {
                    Color.clear.overlay(alignment: .bottom) { Rectangle().fill(Theme.ok).frame(height: part > 0 ? max(2, 44 * part) : 0) }
                    Color.clear.overlay(alignment: .top) { Rectangle().fill(Theme.danger).frame(height: part < 0 ? max(2, -44 * part) : 0) }
                }
                .frame(maxWidth: 34)
                .help(Text(verbatim: "\(shortDate(weeks[i]["from"]?.string ?? "")): \(cash(weeks[i]["net"]?.int ?? 0))"))
            }
        }
        .frame(height: 92)
        .accessibilityElement().accessibilityLabel(Text("Results of the last weeks"))
        .accessibilityValue(Text(verbatim: weeks.map { cash($0["net"]?.int ?? 0) }.joined(separator: ", ")))
    }
}

// --- the buses ---------------------------------------------------------------------------------

private struct Buses: View {
    var desk: OfficeDesk
    var f: Firm
    @Environment(LauncherStore.self) private var store
    @State private var m = CareerModel.shared
    @State private var asked: Asked?
    @State private var buying: FirmLot?
    @State private var signing: FirmBus?

    var body: some View {
        Block(title: "Your buses", hint: "\(f.buses.count) / \(f.places)") {
            if f.buses.isEmpty { EmptyState(icon: "bus.fill", text: "An empty yard and a lot of room. Your first bus is for sale just below.") }
            Rows(items: f.buses) { own($0) }
        }
        .modifier(Asks(asked: $asked, desk: desk))
        .sheet(item: $buying) { LiverySheet(desk: desk, lot: $0).launcherSheet(store) }
        .sheet(item: $signing) { SignSheet(desk: desk, bus: $0).launcherSheet(store) }
        Block(title: "For sale this week", hint: String(localized: "New offers every Monday")) {
            if f.market.isEmpty { EmptyState(icon: "bus.fill", text: "No bus for sale this week.") }
            Rows(items: f.market) { l in
                OfficeRow {
                    Text(verbatim: l.model.name).font(.inter(14.5, .semibold))
                    Small(parts: [String(localized: l.leased ? "Lease" : l.km < 100 ? "New" : "Used"), kilometres(l.km)])
                } state: {
                    Gauge(label: "Condition", value: l.condition)
                } todo: {
                    HStack(spacing: 12) {
                        Text(verbatim: l.leased ? tr("{money} a week", ["money": cash(l.price)]) : cash(l.price)).font(.inter(17, .bold).monospacedDigit())
                        if desk.may("buy") {
                            Button(l.leased ? "Lease" : "Buy") { buying = l }.buttonStyle(.launcher(.primary, small: true))
                                .disabled(desk.money < l.price || f.buses.count >= f.places)
                        }
                    }
                }
            }
        }
    }

    private func own(_ b: FirmBus) -> some View {
        let left = m.model("inspectionLeft", b.plain, desk.date).int ?? 0
        let repair = m.model("repairPrice", b.plain, desk.prices.repair_point).int ?? 0
        let sign = desk.records[b.id]
        let out = desk.out(b.id)
        return OfficeRow {
            Text(verbatim: m.name(b)).font(.inter(14.5, .semibold))
            Small(parts: [kilometres(b.km), sign?.number, sign?.plate ?? m.kept(b)?.plate, f.staff.filter { $0.bus == b.id }.map(\.name).joined(separator: ", "), b.leased ? String(localized: "Leased") : nil])
            if let out { Small(parts: ["\(String(localized: "On the road")): \(out)"], color: Theme.warn) }
            Small(parts: [b.broken ? String(localized: "Broken down") : left >= 0 ? tr("Inspection due in {n} days", ["n": "\(left)"]) : String(localized: "The inspection has run out")],
                  color: b.broken ? Theme.danger : left < 7 ? Theme.warn : Theme.muted)
        } state: {
            Gauge(label: "Condition", value: b.condition, low: b.condition < 40)
            Gauge(label: "Clean", value: b.clean, low: b.clean < 35)
        } todo: {
            Actions {
                if let log = desk.log { log(b) }
                if desk.shared, out == nil {
                    if desk.may("refuel") {
                        Button { Task { _ = await desk.act("service", ["id": b.id, "what": "refuel"]) } } label: {
                            Image(systemName: b.model.electric == true ? "bolt.fill" : "fuelpump.fill")
                        }
                        .accessibilityLabel(Text(b.model.electric == true ? "Charge" : "Refuel"))
                        .buttonStyle(.launcher(.plain, small: true)).help("The company pays the fuel by the kilometre").disabled(sign?.works.contains("refuel") == true)
                    }
                    if desk.may("sign_bus") {
                        Button { signing = b } label: { Image(systemName: "paintbrush.fill") }
                            .buttonStyle(.launcher(.plain, small: true)).help("Livery, number and plate").accessibilityLabel(Text("Livery, number and plate"))
                    }
                }
                if out == nil, desk.may("service") {
                    service(b, "repair", "Repair", "wrench.and.screwdriver.fill", repair).disabled(b.condition > 99 && !b.broken)
                    service(b, "wash", "Wash", "drop.fill", desk.prices.wash).disabled(b.clean > 99)
                    service(b, "inspect", "Inspection", "checkmark", desk.prices.inspection).disabled(left > 60)
                }
                if out == nil, desk.may("sell") {
                    Button(b.leased ? "Give back" : "Sell") {
                        asked = Asked(title: b.leased ? "Give the bus back" : "Sell the bus", text: tr("{name} leaves your depot, with its plate and its history.", ["name": m.name(b)]), yes: b.leased ? "Give back" : "Sell", op: "sell", id: b.id)
                    }
                    .buttonStyle(.launcher(.ghost, small: true))
                }
            }
        }
    }

    private func service(_ b: FirmBus, _ what: String, _ title: LocalizedStringKey, _ icon: String, _ price: Int) -> some View {
        PriceButton(title: title, icon: icon, price: price) { _ = await desk.act("service", ["id": b.id, "what": what]) }
    }
}

/// A small button that shows its price; its name is told on hover and to VoiceOver.
private struct PriceButton: View {
    var title: LocalizedStringKey
    var icon: String
    var price: Int
    var action: () async -> Void

    var body: some View {
        Button { Task { await action() } } label: { Label { Text(verbatim: cash(price)) } icon: { Image(systemName: icon) } }
            .buttonStyle(.launcher(.plain, small: true)).help(title)
            .accessibilityLabel(Text(title)).accessibilityValue(Text(verbatim: cash(price)))
    }
}

/// How a bus of a shared company looks, for everybody who drives it.
private struct SignSheet: View {
    var desk: OfficeDesk
    var bus: FirmBus
    @Environment(LauncherStore.self) private var store
    @Environment(\.dismiss) private var dismiss
    @State private var paint = ""
    @State private var number = ""
    @State private var plate = ""
    @State private var busy = false

    var body: some View {
        let paints = store.liveries(bus.model.bus)
        CareerSheet(title: bus.model.name) {
            Field("Livery") {
                SelectField(options: paints.contains { $0.value == paint } ? paints : paints + [(value: paint, label: paint)], selection: paint, onChange: { paint = $0 })
            }
            Field("Fleet number") { TextField("Fleet number", text: $number).textFieldStyle(.plain).padding(.horizontal, 10).frame(height: 32).fieldBackground() }
            Field("Number plate") { TextField("Number plate", text: $plate).textFieldStyle(.plain).padding(.horizontal, 10).frame(height: 32).fieldBackground() }
        } foot: {
            Button("Save") {
                busy = true
                Task {
                    if await desk.act("sign_bus", ["id": bus.id, "paint": paint, "number": number, "plate": plate]) { dismiss() }
                    busy = false
                }
            }
            .buttonStyle(.primary).disabled(busy)
        }
        .onAppear {
            let old = desk.records[bus.id]
            (paint, number, plate) = (old?.paint ?? "", old?.number ?? "", old?.plate ?? "")
        }
    }
}

private struct LiverySheet: View {
    var desk: OfficeDesk
    var lot: FirmLot
    @Environment(LauncherStore.self) private var store
    @Environment(\.dismiss) private var dismiss
    @State private var paint = ""
    @State private var busy = false

    var body: some View {
        CareerSheet(title: lot.model.name) {
            if desk.shared {
                Text(verbatim: "\(kilometres(lot.km)), \(String(localized: "Condition")) \(Int(lot.condition.rounded()))")
            } else {
                Field("Livery", help: String(localized: "It joins your depot with its own number plate and keeps its kilometres and its wear.")) {
                    SelectField(options: store.liveries(lot.model.bus), selection: paint, onChange: { paint = $0 })
                }
            }
        } foot: {
            Button {
                busy = true
                Task {
                    if await desk.act("buy", ["id": lot.id, "paint": paint]) { dismiss() }
                    busy = false
                }
            } label: { Text(verbatim: "\(String(localized: lot.leased ? "Lease" : "Buy")), \(cash(lot.price))") }.buttonStyle(.primary).disabled(busy)
        }
    }
}

extension LauncherStore {
    func vehicle(_ file: String) -> VehicleInfo? { lists.vehicles.first { sameBusFile($0.file, file) } }

    func liveries(_ file: String) -> [(value: String, label: String)] {
        let v = vehicle(file)
        let standard = String(localized: "Standard")
        return [(value: "", label: v?.default_paint.flatMap { $0.isEmpty ? nil : "\(standard) (\($0))" } ?? standard)] + (v?.paints ?? []).map { (value: $0, label: $0) }
    }
}

// --- the drivers -------------------------------------------------------------------------------

private struct Staff: View {
    var desk: OfficeDesk
    var f: Firm
    @Environment(LauncherStore.self) private var store
    @State private var m = CareerModel.shared
    @State private var asked: Asked?

    var body: some View {
        Block(title: "Your drivers") {
            if f.staff.isEmpty { EmptyState(icon: "person.3.fill", text: "Nobody yet. A driver needs a line and a bus, and brings in money while you drive.") }
            Rows(items: f.staff) { d in person(d) { work(d) } }
        }
        .modifier(Asks(asked: $asked, desk: desk))
        Block(title: "Looking for work", hint: String(localized: "New faces every Monday")) {
            if f.applicants.isEmpty { EmptyState(icon: "person.fill", text: "Nobody is looking for work this week.") }
            Rows(items: f.applicants) { d in
                person(d) {
                    HStack(spacing: 12) {
                        Small(parts: [wish(d)])
                        if desk.may("hire") {
                            Button("Hire") { Task { _ = await desk.act("hire", ["id": d.id]) } }.buttonStyle(.launcher(.primary, small: true))
                        }
                    }
                }
            }
        }
    }

    private func wish(_ d: FirmDriver) -> String { d.wants == "early" ? String(localized: "Would rather work early") : String(localized: "Would rather work late") }

    private func person<T: View>(_ d: FirmDriver, @ViewBuilder _ todo: @escaping () -> T) -> some View {
        OfficeRow {
            HStack(spacing: 12) {
                Avatar(name: d.name, size: 38)
                VStack(alignment: .leading, spacing: 3) {
                    Text(verbatim: d.name).font(.inter(14.5, .semibold)).lineLimit(1)
                    Small(parts: [m.text("CHARACTERS", d.character), tr("{money} a day", ["money": cash(d.wage)]), d.trainee ? String(localized: "Your trainee") : nil])
                }
            }
        } state: {
            Gauge(label: "Skill", value: d.skill)
            Gauge(label: "Morale", value: d.morale, low: d.morale < 30)
        } todo: {
            todo()
        }
    }

    @ViewBuilder private func work(_ d: FirmDriver) -> some View {
        if desk.may("assign") {
            HStack(spacing: 8) {
                SelectField(options: [(value: "", label: String(localized: "No line"))] + f.contracts.map { (value: $0.id, label: "\(String(localized: "Line")) \($0.line)") }, selection: d.contract, onChange: { give(d, contract: $0) })
                    .accessibilityLabel(Text(verbatim: "\(d.name), \(String(localized: "Line"))"))
                SelectField(options: [(value: "", label: String(localized: "No bus"))] + f.buses.map { (value: $0.id, label: m.name($0)) }, selection: d.bus, onChange: { give(d, bus: $0) })
                    .accessibilityLabel(Text(verbatim: "\(d.name), \(String(localized: "Bus"))"))
            }
        }
        Actions {
            if desk.may("assign") {
                Segmented(items: [("early", "Early"), ("late", "Late")], selection: d.hours) { give(d, hours: $0) }
            }
            if d.hours != d.wants { Small(parts: [wish(d)], color: Theme.warn) }
            if desk.may("dismiss") {
                Button("Dismiss") {
                    asked = Asked(title: "Dismiss", text: tr("{name} leaves with a week of pay, and the others will not like it.", ["name": d.name]), yes: "Dismiss", op: "dismiss", id: d.id)
                }
                .buttonStyle(.launcher(.ghost, small: true))
            }
        }
        if desk.may("care") {
            Actions {
                PriceButton(title: "Send on a course", icon: "book.fill", price: desk.prices.training) { _ = await desk.act("care", ["id": d.id, "what": "train"]) }.disabled(d.skill >= 95)
                Button { Task { _ = await desk.act("care", ["id": d.id, "what": "raise"]) } } label: { Label("Raise", systemImage: "plus") }.buttonStyle(.launcher(.plain, small: true))
                Button { Task { _ = await desk.act("care", ["id": d.id, "what": "leave"]) } } label: { Label("Day off", systemImage: "sun.max.fill") }.buttonStyle(.launcher(.plain, small: true)).disabled(d.morale >= 95)
            }
        }
    }

    private func give(_ d: FirmDriver, contract: String? = nil, bus: String? = nil, hours: String? = nil) {
        Task { _ = await desk.act("assign", ["id": d.id, "contract": contract ?? d.contract, "bus": bus ?? d.bus, "hours": hours ?? d.hours]) }
    }
}

// --- the lines ---------------------------------------------------------------------------------

private struct Lines: View {
    var desk: OfficeDesk
    var f: Firm
    @Environment(LauncherStore.self) private var store
    @State private var m = CareerModel.shared
    @State private var asked: Asked?

    var body: some View {
        Block(title: "Your contracts") {
            if f.contracts.isEmpty { EmptyState(icon: "point.topleft.down.to.point.bottomright.curvepath.fill", text: "No line is yours yet. The town offers some below.") }
            Rows(items: f.contracts) { x in
                let mean = x.marked > 0 ? x.marks / Double(x.marked) : nil
                OfficeRow { facts(x) } state: {
                    Gauge(label: "This week", value: Double(x.done_week), max: Double(x.trips_week), shown: "\(min(x.done_week, x.trips_week))")
                    Gauge(label: aim(x), value: mean ?? 0, low: mean.map { $0 < x.target } ?? false, shown: mean == nil ? "-" : nil)
                } todo: {
                    HStack(spacing: 12) {
                        Small(parts: [tr("Until {date}", ["date": shortDate(x.until)])])
                        if desk.may("give_up") {
                            Button("Give it up") {
                                asked = Asked(title: "Give it up", text: tr("Line {line} goes back to the town. It costs a penalty and part of your good name.", ["line": x.line]), yes: "Give it up", op: "give_up", id: x.id)
                            }
                            .buttonStyle(.launcher(.ghost, small: true))
                        }
                    }
                }
            }
        }
        .modifier(Asks(asked: $asked, desk: desk))
        Block(title: "On offer this week") {
            if f.offers.isEmpty { EmptyState(icon: "point.topleft.down.to.point.bottomright.curvepath.fill", text: "No line on offer this week.") }
            Rows(items: f.offers) { x in
                HStack(spacing: 12) {
                    facts(x)
                    if desk.may("sign") {
                        Button("Sign") { Task { _ = await desk.act("sign", ["id": x.id]) } }.buttonStyle(.launcher(.primary, small: true))
                            .disabled(f.buses.isEmpty).help(f.buses.isEmpty ? "A contract needs a bus first" : "")
                    }
                }
            }
        }
        if !f.tenders.isEmpty {
            Block(title: "Tenders", hint: String(localized: "The best bid takes all the lines of the lot")) {
                Rows(items: f.tenders) { x in
                    OfficeRow {
                        HStack(spacing: 6) { ForEach(x.lines) { LineSign(line: $0.line) } }
                        Small(parts: [x.lines.first.map { store.mapTitle($0.map) }])
                    } state: {
                        Text(verbatim: tr("Decided on {date}", ["date": shortDate(x.closes)])).font(.inter(13))
                    } todo: {
                        if desk.may("bid") {
                            Segmented(items: [("", "No bid"), ("low", "Low price"), ("fair", "Fair price"), ("high", "High price")], selection: x.bid) { b in
                                Task { _ = await desk.act("bid", ["id": x.id, "bid": b]) }
                            }
                        }
                    }
                }
            }
        }
    }

    private func aim(_ x: FirmContract) -> LocalizedStringKey { x.aim == "punctual" ? "Punctuality" : "Smoothness" }

    private func facts(_ x: FirmContract) -> some View {
        HStack(alignment: .top, spacing: 12) {
            LineSign(line: x.line)
            VStack(alignment: .leading, spacing: 3) {
                Text(verbatim: tr("{money} a trip", ["money": cash(x.trip_pay)])).font(.inter(14.5, .semibold))
                Small(parts: [x.map != desk.map ? store.mapTitle(x.map) : nil, tr("{n} trips a week", ["n": "\(x.trips_week)"])])
                Small(parts: [tr("{aim} of at least {n}, for a bonus of {money}", ["aim": x.aim == "punctual" ? String(localized: "Punctuality") : String(localized: "Smoothness"), "n": "\(Int(x.target.rounded()))", "money": cash(x.bonus)])])
            }
            .frame(maxWidth: .infinity, alignment: .leading)
        }
    }
}

// --- the depots --------------------------------------------------------------------------------

private struct Depots: View {
    var desk: OfficeDesk
    var f: Firm
    @Environment(LauncherStore.self) private var store
    @State private var m = CareerModel.shared
    @State private var name = ""

    var body: some View {
        let p = desk.prices
        let money = desk.money
        ForEach(f.depots) { d in
            let used = f.buses.filter { $0.site == d.id }.count
            Block(title: LocalizedStringKey(stringLiteral: d.name), hint: tr("{n} of {all} places taken", ["n": "\(used)", "all": "\(d.places)"])) {
                LazyVGrid(columns: [GridItem(.adaptive(minimum: 40, maximum: 40), spacing: 6)], alignment: .leading, spacing: 6) {
                    ForEach(0 ..< d.places, id: \.self) { i in
                        Image(systemName: "bus.fill").foregroundStyle(i < used ? Theme.accent : Theme.surface4)
                            .frame(width: 40, height: 40).background(Theme.surface2, in: RoundedRectangle(cornerRadius: 6, style: .continuous))
                    }
                }
                .accessibilityHidden(true)
                Actions {
                    if !desk.shared { VisitDepotButton(empty: f.buses.isEmpty).buttonStyle(.primary) }
                    if desk.may("build") { build(d.id, "place", "One more place", "plus", p.place).disabled(money < p.place || d.places >= 20) }
                    if d.workshop { Tag(text: "Workshop", kind: .ok) } else if desk.may("build") {
                        build(d.id, "workshop", "Workshop", "wrench.and.screwdriver.fill", p.workshop).disabled(money < p.workshop).help("Repairs at half the price")
                    }
                    if d.chargers { Tag(text: "Chargers", kind: .ok) } else if desk.may("build") {
                        build(d.id, "chargers", "Chargers", "bolt.fill", p.chargers).disabled(money < p.chargers).help("Electric buses can move in, and their energy costs less")
                    }
                }
            }
        }
        if desk.chapter >= 5, desk.may("build") {
            let own = name.trimmingCharacters(in: .whitespaces)
            Block(title: "Another depot") {
                Field("Depot name") { InputField(prompt: "Grand Paris-Moulon", text: $name) }
                Button {
                    Task { if await desk.act("build", ["what": "depot", "name": own]) { name = "" } }
                } label: { Label { Text(verbatim: "\(String(localized: "Build")), \(cash(p.depot))") } icon: { Image(systemName: "door.garage.closed") } }
                .buttonStyle(.secondary).disabled(own.isEmpty || money < p.depot)
            }
        }
    }

    private func build(_ depot: String, _ what: String, _ title: String.LocalizationValue, _ icon: String, _ price: Int) -> some View {
        Button { Task { _ = await desk.act("build", ["id": depot, "what": what]) } } label: {
            Label { Text(verbatim: "\(String(localized: title)), \(cash(price))") } icon: { Image(systemName: icon) }
        }
        .buttonStyle(.secondary)
    }
}

// --- the founding ------------------------------------------------------------------------------

struct FoundCompany: View {
    @Environment(LauncherStore.self) private var store
    @Environment(\.dismiss) private var dismiss
    @State private var m = CareerModel.shared
    @State private var id = ""
    @State private var name = ""
    @State private var color = Color(hex: 0xF47F30)
    @State private var depot = ""
    @State private var busy = false

    var body: some View {
        let own = name.trimmingCharacters(in: .whitespaces)
        let site = depot.trimmingCharacters(in: .whitespaces)
        CareerSheet(title: String(localized: "Found your company")) {
            Text("From now on you drive for yourself: your trips earn more, and the bills are yours too.").foregroundStyle(Theme.text2).fixedSize(horizontal: false, vertical: true)
            if !m.companies.isEmpty {
                Field("Company") {
                    SelectField(options: [(value: "", label: String(localized: "New company"))] + m.companies.map { (value: $0.id, label: $0.name) }, selection: id, onChange: { id = $0 })
                }
            }
            if id.isEmpty {
                Field("Company name") { InputField(prompt: "Grand Paris Bus", text: $name) }
                ColorPicker("Colour", selection: $color, supportsOpacity: false)
            }
            Field("Depot name") { InputField(prompt: "Grand Paris-Moulon", text: $depot) }
        } foot: {
            Button {
                busy = true
                Task {
                    if await m.act(store, "found", ["id": id, "name": own, "color": id.isEmpty ? color.css : "", "depot": site]) != nil {
                        m.loadCompanies(store)
                        dismiss()
                    }
                    busy = false
                }
            } label: { Label("Open the doors", systemImage: "door.garage.closed") }.buttonStyle(.primary).disabled(busy || (id.isEmpty && own.isEmpty) || site.isEmpty)
        }
        .task { m.loadCompanies(store) }
    }
}

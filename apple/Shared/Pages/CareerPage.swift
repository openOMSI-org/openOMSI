import SwiftUI

let shiftLengths: [(value: String, label: LocalizedStringResource)] = [("30", "About half an hour"), ("60", "About an hour"), ("120", "About two hours"), ("240", "A real working day")]

private var lengthOptions: [(value: String, label: String)] { shiftLengths.map { ($0.value, String(localized: $0.label)) } }

private struct WideKey: EnvironmentKey { static let defaultValue = true }

extension EnvironmentValues {
    /// Room for two columns.
    var wide: Bool {
        get { self[WideKey.self] }
        set { self[WideKey.self] = newValue }
    }
}

/// Career (`launcher/ui/js/pages/career.js`): a driver's own story, from the first day to the
/// whole network.
struct CareerPage: View {
    @Environment(LauncherStore.self) private var store
    @Environment(\.compactLayout) private var compact
    @State private var m = CareerModel.shared
    @State private var founding = false

    var body: some View {
        GeometryReader { geo in
            Scroll {
                VStack(alignment: .leading, spacing: 16) {
                    if let e = m.error { Notice(text: e, kind: .danger) }
                    if let v = m.view {
                        let _ = Money.count(in: v.prices)
                        page(v)
                    } else if m.loaded {
                        CareerBegin(height: geo.size.height)
                    } else {
                        ProgressView().frame(maxWidth: .infinity, minHeight: 200)
                    }
                }
                .padding(.horizontal, compact ? 16 : 24).padding(.top, compact ? 4 : 20).padding(.bottom, 32)
                .frame(maxWidth: .infinity, alignment: .leading)
            }
            .environment(\.wide, geo.size.width > 900)
        }
        // (the trips of a shift appear as the game writes them)
        .background { GameWatch() }
        .task(id: "\(m.running) \(m.view?.career.active != nil)") {
            m.loadDepot()
            repeat {
                await m.load(store)
                try? await Task.sleep(for: .seconds(20))
            } while !Task.isCancelled && m.view?.career.active != nil
        }
        .sheet(isPresented: $founding) { FoundCompany().launcherSheet(store) }
        .sheet(item: $m.report) { ReportSheet(report: $0).launcherSheet(store) }
    }

    @ViewBuilder

private func page(_ v: CareerView) -> some View {
        let c = v.career
        let tabs: [(String, LocalizedStringKey)] = [("today", "Today")] + (c.firm == nil ? [] : [("office", "Office")]) + [("journal", "Journal")]
        let tab = tabs.contains { $0.0 == m.tab } ? m.tab : "today"
        ViewThatFits(in: .horizontal) {
            HStack(spacing: 18) { UnderlineTabs(items: tabs, selection: $m.tab).fixedSize(); Spacer(minLength: 8); facts(c) }
            VStack(alignment: .leading, spacing: 8) { UnderlineTabs(items: tabs, selection: $m.tab); HStack(spacing: 18) { facts(c) } }
        }
        switch tab {
        case "office": if let f = c.firm { Office(v: v, f: f) }
        case "journal": Journal(v: v)
        default:
            Today(v: v)
            Columns(side: 340) {
                WeekCard(c: c)
                MailCard(c: c)
            } right: {
                Chapter(v: v) { founding = true }
                KnownLines(c: c)
                Regulars(c: c)
            }
        }
    }

    @ViewBuilder private func facts(_ c: CareerFile) -> some View {
        Label { Text(verbatim: store.mapTitle(c.map)).lineLimit(1) } icon: { Image(systemName: "map.fill") }.labelStyle(TightLabelStyle()).foregroundStyle(Theme.text2)
        Label { Text(verbatim: "\(c.trust)").font(.inter(14, .bold).monospacedDigit()) } icon: { Image(systemName: "person.fill") }.labelStyle(TightLabelStyle()).foregroundStyle(Theme.text2)
            .help("The dispatcher's trust").accessibilityElement(children: .ignore).accessibilityLabel(Text("The dispatcher's trust")).accessibilityValue(Text(verbatim: "\(c.trust)"))
        Text(verbatim: cash(c.money)).font(.inter(19, .bold).monospacedDigit()).foregroundStyle(c.money < 0 ? Theme.danger : Theme.text).fixedSize()
    }
}

/// The only part of the page that follows the launcher's state, which is new four times a second.
struct GameWatch: View {
    @Environment(LauncherStore.self) private var store
    var body: some View {
        let on = store.snapshot.in_game || store.snapshot.instances.contains { $0.running != false }
        Color.clear.onChange(of: on, initial: true) { CareerModel.shared.running = on }
    }
}

struct ChosenBus: View {
    @Environment(LauncherStore.self) private var store
    var body: some View { Text(verbatim: store.bus?.name ?? String(localized: "Choose a bus")) }
}

extension LauncherStore {
    func mapTitle(_ file: String) -> String { lists.maps.first { depotMapName($0.file).lowercased() == depotMapName(file).lowercased() }?.title ?? depotMapName(file) }
    var mapOptions: [(value: String, label: String)] { lists.maps.map { ($0.file, $0.title) } }
}

// --- the parts of the pages ------------------------------------------------------------------

/// A flat block: a title with a word on its right, no edge.
struct Block<Content: View>: View {
    var title: LocalizedStringKey?
    var hint: String = ""
    @ViewBuilder var content: Content

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            if let title {
                HStack(alignment: .firstTextBaseline, spacing: 10) {
                    Text(title).font(.inter(16, .semibold)).accessibilityAddTraits(.isHeader)
                    Spacer(minLength: 0)
                    Text(verbatim: hint).font(.inter(12.5)).foregroundStyle(Theme.muted).multilineTextAlignment(.trailing)
                }
            }
            content
        }
        .padding(18)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(Theme.surface, in: RoundedRectangle(cornerRadius: Theme.radius, style: .continuous))
    }
}

/// Two columns, or one under the other.
struct Columns<L: View, R: View>: View {
    var side: CGFloat?
    @ViewBuilder var left: L
    @ViewBuilder var right: R
    @Environment(\.wide) private var wide

    var body: some View {
        let l = VStack(alignment: .leading, spacing: 16) { left }.frame(maxWidth: .infinity, alignment: .topLeading)
        let r = VStack(alignment: .leading, spacing: 16) { right }.frame(maxWidth: .infinity, alignment: .topLeading)
        if wide {
            HStack(alignment: .top, spacing: 16) { l; r.frame(width: side) }
        } else {
            l
            r
        }
    }
}

/// Rows with a hairline between them.
struct Rows<Item: Identifiable, Row: View>: View {
    var items: [Item]
    @ViewBuilder var row: (Item) -> Row

    var body: some View {
        VStack(spacing: 0) {
            ForEach(Array(items.enumerated()), id: \.element.id) { i, x in
                if i > 0 { Theme.line.frame(height: 1) }
                row(x).padding(.vertical, 12)
            }
        }
        .padding(.vertical, -6)
    }
}

struct Gauge: View {
    var label: LocalizedStringKey
    var value: Double
    var max: Double = 100
    var low = false
    var shown: String?

    var body: some View {
        HStack(spacing: 10) {
            Text(label).font(.inter(12.5)).foregroundStyle(Theme.muted).lineLimit(1).frame(width: 86, alignment: .leading)
            ProgressBar(value: value / Swift.max(1, max), color: low ? Theme.danger : Theme.accent)
            Text(verbatim: shown ?? "\(Int(value.rounded()))").font(.inter(13, .bold).monospacedDigit()).frame(width: 30, alignment: .trailing)
        }
        .accessibilityElement(children: .combine)
    }
}

/// A line's number as its destination sign shows it.
struct LineSign: View {
    var line: String
    var size: CGFloat = 14
    var body: some View {
        Text(verbatim: line).font(.inter(size, .heavy).monospacedDigit()).foregroundStyle(Theme.signText).lineLimit(1)
            .padding(.horizontal, size * 0.55).padding(.vertical, size * 0.25).frame(minWidth: size * 3)
            .background(Theme.signBg, in: RoundedRectangle(cornerRadius: size > 20 ? Theme.radiusSm : 4, style: .continuous))
    }
}

/// Someone speaking: who they are, and what they say.
struct Says<Under: View>: View {
    var note: CareerNote
    @ViewBuilder var under: Under
    @State private var m = CareerModel.shared

    init(note: CareerNote, @ViewBuilder under: () -> Under = { EmptyView() }) {
        self.note = note
        self.under = under()
    }

    var body: some View {
        let name = m.speaker(note)
        let role = m.role(note)
        HStack(alignment: .top, spacing: 12) {
            Avatar(name: name.isEmpty ? role ?? "" : name, size: 38)
            VStack(alignment: .leading, spacing: 4) {
                HStack(spacing: 8) {
                    Text(verbatim: name.isEmpty ? role ?? "" : name).font(.inter(14, .bold))
                    if !name.isEmpty, let role { Text(verbatim: role).font(.inter(12.5)).foregroundStyle(Theme.muted) }
                }
                Text(verbatim: m.words(note)).font(.inter(14.5)).foregroundStyle(Theme.text2).fixedSize(horizontal: false, vertical: true)
                under
            }
            .frame(maxWidth: .infinity, alignment: .leading)
        }
    }
}

private struct Gain: View {
    var icon: String
    var value: Int
    var of: LocalizedStringKey
    var show: (Int) -> String = { "\($0)" }

    var body: some View {
        if value != 0 {
            HStack(spacing: 5) {
                Image(systemName: icon).font(.system(size: 13))
                Text(verbatim: (value > 0 ? "+" : "") + show(value)).font(.inter(14, .bold).monospacedDigit())
            }
            .foregroundStyle(value > 0 ? Theme.ok : Theme.danger)
            .help(of).accessibilityElement(children: .ignore).accessibilityLabel(Text(of)).accessibilityValue(Text(verbatim: show(value)))
        }
    }
}

struct Entries: View {
    var list: [CareerEntry]
    @State private var m = CareerModel.shared

    var body: some View {
        VStack(spacing: 7) {
            ForEach(list.indices, id: \.self) { i in
                let e = list[i]
                HStack(alignment: .firstTextBaseline, spacing: 12) {
                    Text(verbatim: m.text("ENTRIES", e.kind)) + Text(verbatim: e.about.isEmpty ? "" : "  \(e.about)").foregroundColor(Theme.muted)
                    Spacer(minLength: 0)
                    Text(verbatim: cash(e.amount)).font(.inter(14, .bold).monospacedDigit()).foregroundStyle(e.amount < 0 ? Theme.danger : Theme.ok)
                }
                .font(.inter(14))
            }
        }
    }
}

/// A question or a form over the page: its title, the content, the buttons.
struct CareerSheet<Content: View, Foot: View>: View {
    var title: String
    @ViewBuilder var content: Content
    @ViewBuilder var foot: Foot
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        VStack(spacing: 0) {
            HStack {
                Text(verbatim: title).font(.inter(17, .semibold))
                Spacer()
                Button { dismiss() } label: { Image(systemName: "xmark") }.buttonStyle(.ghost).accessibilityLabel(Text("Close"))
            }
            .padding(.horizontal, 20).padding(.top, 16).padding(.bottom, 10)
            Scroll { VStack(alignment: .leading, spacing: 16) { content }.padding(.horizontal, 20).padding(.vertical, 6).frame(maxWidth: .infinity, alignment: .leading) }
            HStack(spacing: 8) { Spacer(); foot }.padding(.horizontal, 20).padding(.vertical, 14)
        }
        .background(Theme.surface.ignoresSafeArea())
        #if os(macOS)
        .frame(width: 640).frame(minHeight: 300, maxHeight: 720)
        #endif
    }
}

/// The photo of the moment under the words of the day.
private struct Hero<Content: View>: View {
    var height: CGFloat
    @ViewBuilder var content: Content
    @Environment(\.compactLayout) private var compact

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            Spacer(minLength: 24)
            content
        }
        .foregroundStyle(.white)
        .padding(.horizontal, compact ? 18 : 32).padding(.vertical, compact ? 18 : 28)
        .frame(maxWidth: .infinity, minHeight: height, alignment: .bottomLeading)
        .background {
            ZStack {
                Color(hex: 0x1B1917)
                PhotoLayer()
                LinearGradient(stops: [.init(color: .black.opacity(0.7), location: 0), .init(color: .clear, location: 0.55)], startPoint: .bottom, endPoint: .top)
                LinearGradient(stops: [.init(color: .black.opacity(0.8), location: 0), .init(color: .black.opacity(0.4), location: 0.55), .init(color: .black.opacity(0.05), location: 1)], startPoint: .leading, endPoint: .trailing)
            }
        }
        .overlay(alignment: .topTrailing) { PhotoCredit().padding(.horizontal, 16).padding(.top, 12) }
        .clipShape(RoundedRectangle(cornerRadius: Theme.radius, style: .continuous))
        .accessibilityElement(children: .contain)
    }
}

private struct HeroTitle: View {
    var text: String
    @Environment(\.compactLayout) private var compact
    var body: some View {
        Text(verbatim: text).font(.inter(compact ? 32 : 48, .bold)).tracking(-1.4).lineLimit(2).minimumScaleFactor(0.5).fixedSize(horizontal: false, vertical: true).accessibilityAddTraits(.isHeader)
    }
}

private struct Eyebrow: View {
    var text: String
    var body: some View { Text(verbatim: text).font(.inter(14, .semibold)).foregroundStyle(Color(hex: 0xFFB07A)) }
}

private struct Pitch: View {
    var text: String
    var body: some View { Text(verbatim: text).font(.inter(15.5)).foregroundStyle(Color(hex: 0xE4E4E4)).frame(maxWidth: 680, alignment: .leading).fixedSize(horizontal: false, vertical: true) }
}

/// Buttons side by side, or one under the other when they do not fit.
struct Actions<Content: View>: View {
    @ViewBuilder var content: Content
    var body: some View {
        ViewThatFits(in: .horizontal) {
            HStack(spacing: 10) { content }
            VStack(alignment: .leading, spacing: 8) { content }
        }
    }
}

// --- the first page --------------------------------------------------------------------------

private struct CareerBegin: View {
    var height: CGFloat
    @Environment(LauncherStore.self) private var store
    @State private var m = CareerModel.shared
    @State private var open = false

    private static let promises: [(LocalizedStringKey, LocalizedStringKey)] = [
        ("A roster from the real timetable", "Early, late and night shifts cut out of the lines of your map, as long as you have time for."),
        ("People who remember you", "A tutor, a dispatcher, regulars at their stops, and a rival who would like you to fail."),
        ("A company, if you want one", "Buy a used bus, hire drivers, sign lines. Or stay at the wheel to the end: that is an ending too."),
    ]

    var body: some View {
        Hero(height: min(540, max(260, height * 0.52))) {
            Eyebrow(text: String(localized: "Career"))
            HeroTitle(text: String(localized: "Tomorrow, 5:12. Your first bus."))
            Pitch(text: String(localized: "Begin as a trainee on a map you love. Learn its lines, win its people over, and one day put your own name on the depot door."))
            Button { open = true } label: { Label("Begin a career", systemImage: "play.fill") }
                .buttonStyle(.launcher(.primary, big: true)).disabled(store.lists.maps.isEmpty).padding(.top, 8)
        }
        LazyVGrid(columns: [GridItem(.adaptive(minimum: 300), spacing: 36, alignment: .topLeading)], alignment: .leading, spacing: 20) {
            ForEach(Self.promises.indices, id: \.self) { i in
                VStack(alignment: .leading, spacing: 6) {
                    Text(Self.promises[i].0).font(.inter(17, .semibold)).accessibilityAddTraits(.isHeader)
                    Text(Self.promises[i].1).font(.inter(14)).foregroundStyle(Theme.text2).fixedSize(horizontal: false, vertical: true)
                }
            }
        }
        .padding(.horizontal, 8).padding(.top, 12)
        Theme.line.frame(height: 1).padding(.horizontal, 8)
        LazyVGrid(columns: [GridItem(.adaptive(minimum: 300), spacing: 36, alignment: .topLeading)], alignment: .leading, spacing: 20) {
            ForEach(Array(m.texts("CHAPTERS").enumerated()), id: \.offset) { i, c in
                HStack(alignment: .firstTextBaseline, spacing: 12) {
                    Text(verbatim: "\(i + 1)").font(.inter(15, .bold).monospacedDigit()).foregroundStyle(Theme.accent)
                    VStack(alignment: .leading, spacing: 3) {
                        Text(verbatim: tr(c[0])).font(.inter(14.5, .semibold))
                        Text(verbatim: tr(c[1])).font(.inter(13)).foregroundStyle(Theme.muted).fixedSize(horizontal: false, vertical: true)
                    }
                }
            }
        }
        .padding(.horizontal, 8)
        .sheet(isPresented: $open) { NewCareer().launcherSheet(store) }
    }
}

private struct NewCareer: View {
    @Environment(LauncherStore.self) private var store
    @Environment(\.dismiss) private var dismiss
    @State private var m = CareerModel.shared
    @State private var name = ""
    @State private var map = ""
    @State private var difficulty = "normal"
    @State private var minutes = "30"
    @State private var start = "trainee"
    @State private var busy = false

    var body: some View {
        CareerSheet(title: String(localized: "Begin a career")) {
            Field("Your name") { InputField(prompt: "Your name", text: $name) }
            Field("Map") { SelectField(options: store.mapOptions, selection: map, onChange: { map = $0 }) }
            Field("How demanding?") {
                VStack(spacing: 0) {
                    ForEach(m.texts("DIFFICULTIES"), id: \.self) { d in
                        let on = d[0] == difficulty
                        Button { difficulty = d[0] } label: {
                            HStack(alignment: .firstTextBaseline, spacing: 12) {
                                Image(systemName: on ? "largecircle.fill.circle" : "circle").foregroundStyle(on ? Theme.accent : Theme.muted)
                                VStack(alignment: .leading, spacing: 2) {
                                    Text(verbatim: tr(d[1])).font(.inter(14, .semibold))
                                    Text(verbatim: tr(d[2])).font(.inter(13)).foregroundStyle(Theme.muted).multilineTextAlignment(.leading).fixedSize(horizontal: false, vertical: true)
                                }
                                Spacer(minLength: 0)
                            }
                            .padding(.vertical, 8).contentShape(Rectangle())
                        }
                        .buttonStyle(.padPlain).accessibilityAddTraits(on ? .isSelected : [])
                    }
                }
            }
            Field("Length of a shift", help: String(localized: "You can change it later, and stop after any trip.")) {
                SelectField(options: lengthOptions, selection: minutes, onChange: { minutes = $0 })
            }
            Field("Where do you begin?") {
                Segmented(items: [("trainee", "As a trainee"), ("owner", "With my own company")], selection: start) { start = $0 }
            }
        } foot: {
            if busy {
                ProgressView().controlSize(.small)
                Text("Reading the timetables…").font(.inter(13)).foregroundStyle(Theme.muted)
            }
            Button { begin() } label: { Label("Begin", systemImage: "play.fill") }.buttonStyle(.primary)
                .disabled(busy || map.isEmpty || name.trimmingCharacters(in: .whitespaces).isEmpty)
        }
        .interactiveDismissDisabled(busy)
        .onAppear {
            name = store.snapshot.config.profile
            map = store.map?.file ?? store.lists.maps.first?.file ?? ""
        }
    }

    private func begin() {
        busy = true
        Task {
            // (the map's own years: the bridge fits the date as the map is chosen)
            store.act("select_map", ["file": map])
            let args: [String: Any] = ["map": map, "name": name.trimmingCharacters(in: .whitespaces), "difficulty": difficulty, "minutes": Int(minutes) ?? 30, "owner": start == "owner", "date": store.choice.date]
            if await m.begin(store, args) { dismiss() }
            busy = false
        }
    }
}

// --- today -----------------------------------------------------------------------------------

private struct Today: View {
    var v: CareerView
    @Environment(LauncherStore.self) private var store
    @Environment(\.compactLayout) private var compact
    @State private var m = CareerModel.shared
    @State private var bus: String?
    @State private var busy = false
    @State private var staying = false

    var body: some View {
        let c = v.career
        let day = c.today
        let shift = c.active?.shift ?? day?.shift
        let incident = c.active?.evening ?? day?.incident
        let waiting = incident != nil && incident?.chosen == nil
        let trips = c.active?.trips ?? []
        Hero(height: compact ? 230 : 330) {
            Eyebrow(text: tr("Chapter {n}: {title}", ["n": "\(c.chapter)", "title": tr(m.texts("CHAPTERS")[c.chapter - 1][0])]))
            if let shift {
                HStack(spacing: 16) {
                    LineSign(line: shift.line, size: compact ? 22 : 30)
                    HeroTitle(text: shift.to)
                }
                Pitch(text: [
                    longDate(c.date),
                    "\(shiftKind(shift)), \(hhmm(shift.start)) - \(hhmm(shift.end))",
                    tr(shift.trips == 1 ? "1 trip, {km} km" : "{n} trips, {km} km", ["n": "\(shift.trips)", "km": "\(Int(shift.km.rounded()))"]),
                ].joined(separator: " | "))
                if let day {
                    Label { Text(verbatim: m.text("GOALS", day.goal.id)) } icon: { Image(systemName: "flag.fill") }
                        .labelStyle(TightLabelStyle()).font(.inter(14.5, .semibold)).foregroundStyle(Color(hex: 0xFFB07A))
                }
            } else {
                HeroTitle(text: String(localized: "A day of rest"))
                Pitch(text: tr("{date}. The buses run without you today. If you miss them already, take a shift from the roster below.", ["date": longDate(c.date)]))
            }
            Actions { buttons(c, shift, waiting) }.padding(.top, 8)
        }
        .confirm("Stay at home today?", isPresented: $staying) {
            Button("Stay at home") { once { await m.endDay(store) } }
        } message: {
            Text("Someone else has to drive your shift. The dispatcher will remember it.")
        }
        .onAppear(perform: takeFavourite)
        .onChange(of: store.lists.vehicles.count) { takeFavourite() }
        .onChange(of: store.picker) { was, now in
            if was == .bus, now == nil, c.firm == nil, !store.choice.bus.isEmpty { Task { await m.act(store, "favourite", ["bus": store.choice.bus]) } }
        }
        if let incident { IncidentBlock(incident: incident) }
        if !trips.isEmpty {
            Block(title: "Driven today") {
                ForEach(trips) { DrivenRow(trip: $0, v: v, canCall: true) }
            }
        }
    }

    private func takeFavourite() {
        let c = v.career
        if c.firm == nil, !c.favourite_bus.isEmpty, let b = store.lists.vehicles.first(where: { sameBusFile($0.file, c.favourite_bus) }), b.file != store.choice.bus {
            store.act("select_bus", ["file": b.file])
        }
    }

    @ViewBuilder private func buttons(_ c: CareerFile, _ shift: CareerShift?, _ waiting: Bool) -> some View {
        let running = m.running
        let trips = c.active?.trips.count ?? 0
        if c.active != nil {
            Button { once { await m.endDay(store) } } label: { Label("End the day", systemImage: "stop.fill") }
                .buttonStyle(.launcher(.primary, big: true)).disabled(busy || running || waiting || trips == 0)
            Text(verbatim: running ? String(localized: "You are on duty. Your trips appear here when you leave the game.")
                : trips > 0 ? tr("{n} of {all} trips driven", ["n": "\(trips)", "all": "\(shift?.trips ?? 0)"]) : String(localized: "No trip finished yet."))
                .font(.inter(13.5)).foregroundStyle(Color(hex: 0xE4E4E4)).lineLimit(2)
            if !running {
                Button { m.resume(store) } label: { Label("Drive on", systemImage: "play.fill") }.buttonStyle(.secondary).disabled(busy)
                if trips == 0 { Button("Put the shift back") { once { await m.act(store, "stand_down") } }.buttonStyle(.secondary).disabled(busy) }
            }
        } else if shift != nil {
            let fit = c.firm.map { m.fitBuses($0, c.date) } ?? []
            let chosen = bus.flatMap { b in b.isEmpty || fit.contains { $0.id == b } ? b : nil } ?? fit.first?.id ?? ""
            Button { once { await m.startShift(store, bus: chosen) } } label: { Label("Start the shift", systemImage: "play.fill") }
                .buttonStyle(.launcher(.primary, big: true)).disabled(busy || waiting || running || store.lists.vehicles.isEmpty)
            if !chosen.isEmpty {
                Button { once { await m.startShift(store, bus: chosen, fromDepot: true) } } label: { Label("From the depot", systemImage: "figure.walk") }
                    .buttonStyle(.launcher(.plain, big: true)).disabled(busy || waiting || running || store.lists.vehicles.isEmpty)
                    .help("Walk to your bus, get in and drive out of the gate into your shift")
            }
            if c.firm?.buses.isEmpty == false {
                SelectField(options: [(value: "", label: String(localized: "A bus lent by the town"))] + fit.map { (value: $0.id, label: m.name($0)) }, selection: chosen, onChange: { bus = $0 })
                    .frame(maxWidth: 280)
            } else {
                Button { store.picker = .bus } label: {
                    Label { ChosenBus() } icon: { Image(systemName: "bus.fill") }
                }
                .buttonStyle(.secondary)
            }
            Button(c.firm != nil ? "Leave today to the drivers" : "Stay at home") {
                if c.firm == nil { staying = true } else { once { await m.endDay(store) } }
            }
            .buttonStyle(.secondary).disabled(busy || waiting)
        } else {
            Button { once { await m.endDay(store) } } label: { Label("Go on to tomorrow", systemImage: "arrow.right") }
                .buttonStyle(.launcher(.primary, big: true)).disabled(busy)
        }
    }

    private func once(_ f: @escaping () async -> Void) {
        busy = true
        Task {
            await f()
            busy = false
        }
    }
}

private func shiftKind(_ s: CareerShift) -> String {
    switch s.kind {
    case "early": String(localized: "Early shift")
    case "late": String(localized: "Late shift")
    case "night": String(localized: "Night shift")
    default: String(localized: "Day shift")
    }
}

private struct IncidentBlock: View {
    var incident: CareerIncident
    @Environment(LauncherStore.self) private var store
    @State private var m = CareerModel.shared
    @State private var busy = false

    var body: some View {
        Block {
            Says(note: incident.note) {
                if incident.chosen == nil {
                    Actions {
                        ForEach(incident.answers.indices, id: \.self) { i in
                            Button(m.words(incident.answers[i], of: incident.note)) {
                                busy = true
                                Task {
                                    await m.act(store, "answer", ["choice": i])
                                    busy = false
                                }
                            }
                            .buttonStyle(.secondary).disabled(busy)
                        }
                    }
                    .padding(.top, 6)
                }
            }
            if let i = incident.chosen, incident.answers.indices.contains(i), let r = incident.reply, !r.kind.isEmpty || r.text?.isEmpty == false {
                Theme.line.frame(height: 1)
                VStack(alignment: .leading, spacing: 5) {
                    Text(verbatim: m.words(incident.answers[i], of: incident.note)).font(.inter(14, .semibold))
                    Text(verbatim: m.words(r)).font(.inter(14)).foregroundStyle(Theme.text2).fixedSize(horizontal: false, vertical: true)
                    HStack(spacing: 14) {
                        Gain(icon: "star.fill", value: Int(r.vars["reputation"] ?? "") ?? 0, of: "Reputation")
                        Gain(icon: "banknote", value: Int(r.vars["money"] ?? "") ?? 0, of: "Money", show: cash)
                    }
                }
                .padding(.leading, 50)
            }
        }
    }
}

private struct DrivenRow: View {
    var trip: CareerTrip
    var v: CareerView
    var canCall = false
    @Environment(LauncherStore.self) private var store
    @Environment(\.wide) private var wide

    private static let parts: [(String, LocalizedStringKey)] = [("punctuality", "Punctuality"), ("smoothness", "Smoothness"), ("safety", "Safety"), ("passengers", "Passengers"), ("tickets", "Tickets")]

    var body: some View {
        HStack(alignment: .top, spacing: 14) {
            Text(verbatim: "\(Int(trip.mark.rounded()))").font(.inter(24, .bold).monospacedDigit()).foregroundStyle(markColor(trip.mark, v)).frame(width: 46, alignment: .leading)
            VStack(alignment: .leading, spacing: 6) {
                Text(verbatim: trip.terminus).font(.inter(14.5, .semibold)).lineLimit(1)
                LazyVGrid(columns: [GridItem(.adaptive(minimum: 90), spacing: 14)], alignment: .leading, spacing: 8) {
                    ForEach(Self.parts, id: \.0) { key, label in
                        if let n = trip.marks[key] ?? nil {
                            VStack(alignment: .leading, spacing: 4) {
                                Text(label).font(.inter(11.5)).foregroundStyle(Theme.muted).lineLimit(1).minimumScaleFactor(0.8)
                                ProgressBar(value: n / 100)
                            }
                            .accessibilityElement(children: .ignore).accessibilityLabel(Text(label)).accessibilityValue(Text(verbatim: "\(Int(n.rounded()))"))
                        }
                    }
                }
            }
            if canCall {
                Button(trip.unfair ? "Count it after all" : "That was unfair") {
                    Task { await CareerModel.shared.act(store, "unfair", ["time": trip.time, "on": !trip.unfair]) }
                }
                .buttonStyle(.launcher(.ghost, small: true)).help("A trip spoilt by something that was not your doing does not have to count")
            }
        }
        .opacity(trip.unfair ? 0.55 : 1)
    }
}

private func markColor(_ mark: Double, _ v: CareerView) -> Color { mark >= v.great ? Theme.accentLight : mark >= v.good ? Theme.ok : Theme.text }

// --- the week --------------------------------------------------------------------------------

private struct WeekCard: View {
    var c: CareerFile
    @Environment(LauncherStore.self) private var store
    @Environment(\.compactLayout) private var compact
    @State private var open: CareerDay?

    var body: some View {
        Block(title: "Your roster", hint: c.firm != nil ? "" : c.swaps == 0 ? String(localized: "One swap this week is on the house") : String(localized: "More swaps cost the dispatcher's patience")) {
            Rows(items: c.week) { row($0) }
        }
        .sheet(item: $open) { SwapSheet(day: $0).launcherSheet(store) }
    }

    private func row(_ d: CareerDay) -> some View {
        let locked = d.done || d.date < c.date || c.active != nil || d.date == c.answered || d.others.isEmpty
        let today = d.date == c.date
        return Button { open = d } label: {
            HStack(spacing: 12) {
                Text(verbatim: careerDay(d.date).formatted(.dateTime.weekday(compact ? .abbreviated : .wide).day()))
                    .font(.inter(14, today ? .bold : .medium)).foregroundStyle(today ? Theme.accentLight : Theme.text).lineLimit(1).frame(width: compact ? 70 : 120, alignment: .leading)
                if let s = d.shift {
                    LineSign(line: s.line)
                    VStack(alignment: .leading, spacing: 1) {
                        Text(verbatim: s.to).font(.inter(14)).lineLimit(1)
                        Text(verbatim: shiftKind(s) + (d.overtime ? " | \(String(localized: "Overtime"))" : "")).font(.inter(12)).foregroundStyle(Theme.muted).lineLimit(1)
                    }
                    Spacer(minLength: 6)
                    Text(verbatim: "\(hhmm(s.start)) - \(hhmm(s.end))").font(.inter(13.5).monospacedDigit()).foregroundStyle(Theme.text2).fixedSize()
                } else {
                    Text("Rest").font(.inter(14)).foregroundStyle(Theme.muted)
                    Spacer(minLength: 6)
                }
                Text(verbatim: d.mark.map { "\(Int($0.rounded()))" } ?? "").font(.inter(14, .bold).monospacedDigit()).frame(width: 28, alignment: .trailing)
                Image(systemName: "pencil").font(.system(size: 13)).foregroundStyle(Theme.muted).opacity(locked ? 0 : 1)
            }
            .opacity(d.done || d.date < c.date ? 0.6 : 1)
            .contentShape(Rectangle())
        }
        .buttonStyle(.padPlain).disabled(locked)
        .accessibilityHint(locked ? Text(verbatim: "") : Text("Swap this day"))
    }
}

private struct SwapSheet: View {
    var day: CareerDay
    @Environment(LauncherStore.self) private var store
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        CareerSheet(title: day.shift != nil ? String(localized: "Swap this day") : String(localized: "Work on a day of rest")) {
            if day.shift == nil { Text("Overtime is paid a quarter more, and the dispatcher will thank you for it.").foregroundStyle(Theme.text2) }
            VStack(spacing: 0) {
                ForEach(day.others.indices, id: \.self) { i in
                    let s = day.others[i]
                    Button {
                        Task {
                            if await CareerModel.shared.act(store, "swap", ["date": day.date, "choice": i]) != nil { dismiss() }
                        }
                    } label: {
                        HStack(spacing: 12) {
                            LineSign(line: s.line)
                            VStack(alignment: .leading, spacing: 1) {
                                Text(verbatim: s.to).font(.inter(14)).lineLimit(1)
                                Text(verbatim: shiftKind(s)).font(.inter(12)).foregroundStyle(Theme.muted)
                            }
                            Spacer(minLength: 6)
                            Text(verbatim: "\(hhmm(s.start)) - \(hhmm(s.end))").font(.inter(13.5).monospacedDigit()).foregroundStyle(Theme.text2)
                        }
                        .padding(.vertical, 10).contentShape(Rectangle())
                    }
                    .buttonStyle(.padPlain)
                }
            }
        } foot: {
            Button("Cancel") { dismiss() }.buttonStyle(.secondary)
        }
    }
}

// --- beside it -------------------------------------------------------------------------------

private struct Chapter: View {
    var v: CareerView
    var found: () -> Void
    @Environment(LauncherStore.self) private var store
    @State private var m = CareerModel.shared
    @State private var ending: String?

    var body: some View {
        let c = v.career
        let all = m.texts("CHAPTERS")
        Block {
            VStack(alignment: .leading, spacing: 4) {
                Text(verbatim: "\(tr("Chapter {n}", ["n": "\(c.chapter)"])) / \(all.count)").font(.inter(12.5)).foregroundStyle(Theme.muted)
                Text(verbatim: tr(all[c.chapter - 1][0])).font(.inter(19, .bold)).accessibilityAddTraits(.isHeader)
                Text(verbatim: tr(all[c.chapter - 1][1])).font(.inter(14)).foregroundStyle(Theme.text2).fixedSize(horizontal: false, vertical: true)
            }
            ForEach(v.progress.filter { $0.id != "found" }) { p in
                VStack(spacing: 5) {
                    HStack {
                        Text(verbatim: m.text("STEPS", p.id)).font(.inter(13.5))
                        Spacer(minLength: 6)
                        if p.need > 1 { Text(verbatim: "\(p.have) / \(p.need)").font(.inter(13.5, .bold).monospacedDigit()) }
                        else if p.have >= p.need { Image(systemName: "checkmark").font(.system(size: 13, weight: .bold)).foregroundStyle(Theme.ok) }
                        else { Text(verbatim: "-") }
                    }
                    ProgressBar(value: Double(p.have) / Double(max(1, p.need)))
                }
            }
            if v.can_found { Button(action: found) { Label("Found your company", systemImage: "door.garage.closed") }.buttonStyle(.primary) }
            ForEach(v.endings.filter { $0 != c.ending }, id: \.self) { e in
                Button { ending = e } label: { Label { Text(verbatim: tr(m.ending(e)[0])) } icon: { Image(systemName: "star.fill") } }.buttonStyle(.primary)
            }
            if !c.ending.isEmpty { Tag(text: m.ending(c.ending)[0], kind: .accent) }
        }
        .confirm("This is my ending", item: $ending) { e in
            Button("This is my ending") { Task { await m.act(store, "finish", ["ending": e]) } }
        } message: { e in
            Text(verbatim: tr(m.ending(e)[1]) + "\n" + String(localized: "The career goes on afterwards, as freely as you like."))
        }
    }
}

private struct KnownLines: View {
    var c: CareerFile
    @Environment(LauncherStore.self) private var store
    @State private var m = CareerModel.shared

    var body: some View {
        let known = m.model("knownLines", c.plain).list.map(\.list)
        if !known.isEmpty {
            Block(title: "Your name on the lines") {
                ForEach(known, id: \.self) { x in
                    HStack(spacing: 10) {
                        LineSign(line: x[0].string ?? "")
                        ProgressBar(value: (x[1].double ?? 0) / 100)
                        Text(verbatim: x[1].string ?? "").font(.inter(13.5, .bold).monospacedDigit()).frame(width: 30, alignment: .trailing)
                    }
                    .accessibilityElement(children: .combine)
                }
                if c.chapter >= 3 {
                    Field("Your own line") {
                        SelectField(options: c.lines.filter { $0.map == c.map }.map { (value: $0.line, label: $0.line) }, selection: c.own_line, onChange: { line in
                            Task { await m.act(store, "line", ["line": line]) }
                        }, placeholder: "Choose a line")
                    }
                }
            }
        }
    }
}

private struct Regulars: View {
    var c: CareerFile
    @State private var m = CareerModel.shared

    var body: some View {
        let all = m.model("closeRegulars", c.plain).list
        if !all.isEmpty {
            Block(title: "Your regulars") {
                ForEach(all, id: \.self) { r in
                    let n = r["friend"]?.int ?? 0
                    HStack(spacing: 10) {
                        Avatar(name: r["name"]?.string ?? "")
                        VStack(alignment: .leading, spacing: 1) {
                            Text(verbatim: r["name"]?.string ?? "").font(.inter(14, .semibold)).lineLimit(1)
                            Text(verbatim: r["stop"]?.string ?? "").font(.inter(12.5)).foregroundStyle(Theme.muted).lineLimit(1)
                        }
                        Spacer(minLength: 6)
                        HStack(spacing: 4) {
                            ForEach([1, 3, 6, 10], id: \.self) { step in Circle().fill(n >= step ? Theme.accent : Theme.surface3).frame(width: 8, height: 8) }
                        }
                        .accessibilityElement().accessibilityLabel(Text(verbatim: tr("{n} trips together", ["n": "\(n)"])))
                    }
                }
            }
        }
    }
}

private struct MailCard: View {
    var c: CareerFile
    @Environment(LauncherStore.self) private var store
    @State private var n = 4

    var body: some View {
        let unread = c.inbox.contains { !$0.read }
        Block(title: "Messages") {
            ForEach(c.inbox.prefix(n)) { x in
                Says(note: x.note)
                    .overlay(alignment: .topTrailing) { if !x.read { Circle().fill(Theme.accent).frame(width: 8, height: 8) } }
            }
            if c.inbox.count > n { Button("Show older messages") { n += 10 }.buttonStyle(.ghost) }
        }
        .task(id: unread) {
            guard unread, (try? await Task.sleep(for: .seconds(4))) != nil else { return }
            await CareerModel.shared.act(store, "read")
        }
    }
}

// --- the evening's report ----------------------------------------------------------------------

private struct ReportSheet: View {
    var report: CareerReport
    @Environment(\.dismiss) private var dismiss
    @State private var m = CareerModel.shared

    var body: some View {
        CareerSheet(title: longDate(report.date)) {
            if let v = m.view {
                if let n = report.chapter, let ch = m.texts("CHAPTERS").dropFirst(n - 1).first {
                    VStack(alignment: .leading, spacing: 4) {
                        Text(verbatim: tr("Chapter {n}", ["n": "\(n)"])).font(.inter(13, .semibold)).foregroundStyle(Theme.accentLight)
                        Text(verbatim: tr(ch[0])).font(.inter(22, .bold))
                        Text(verbatim: tr(ch[1])).foregroundStyle(Theme.text2).fixedSize(horizontal: false, vertical: true)
                    }
                }
                if let mark = report.mark { top(mark, v) }
                if let w = report.word { Says(note: w) }
                ForEach(report.trips) { DrivenRow(trip: $0, v: v) }
                if !report.entries.isEmpty { Entries(list: report.entries) }
                if let f = report.fleet, f.trips > 0 {
                    Notice(text: tr("Meanwhile your drivers made {n} trips: {earned} earned, {spent} spent.", ["n": "\(f.trips)", "earned": cash(f.earned), "spent": cash(f.spent)]), icon: "person.3.fill")
                }
                if report.mark == nil, report.word == nil, (report.fleet?.trips ?? 0) == 0 {
                    Text("A quiet day. Tomorrow the board has a line for you again.").foregroundStyle(Theme.text2)
                }
            }
        } foot: {
            Button("Good night") { dismiss() }.buttonStyle(.primary)
        }
    }

    private func top(_ mark: Double, _ v: CareerView) -> some View {
        HStack(alignment: .top, spacing: 28) {
            VStack(alignment: .leading, spacing: 2) {
                Text(verbatim: "\(Int(mark.rounded()))").font(.inter(56, .bold).monospacedDigit()).foregroundStyle(markColor(mark, v))
                Text(verbatim: m.grade(mark)).font(.inter(14, .semibold))
            }
            VStack(alignment: .leading, spacing: 8) {
                HStack(alignment: .firstTextBaseline, spacing: 8) {
                    Text(verbatim: cash(report.entries.reduce(0) { $0 + $1.amount })).font(.inter(24, .bold).monospacedDigit())
                    Text("Earned today").foregroundStyle(Theme.muted)
                }
                HStack(spacing: 14) {
                    Gain(icon: "star.fill", value: report.reputation, of: "Reputation")
                    Gain(icon: "person.fill", value: report.trust, of: "The dispatcher's trust")
                }
                Label { Text(verbatim: m.text("GOALS", report.goal.id)) } icon: { Image(systemName: report.goal_met ? "checkmark" : "flag.fill") }
                    .labelStyle(TightLabelStyle()).foregroundStyle(report.goal_met ? Theme.ok : Theme.muted)
            }
            .padding(.top, 10)
        }
    }
}

// --- the journal -------------------------------------------------------------------------------

private struct Journal: View {
    var v: CareerView
    @Environment(LauncherStore.self) private var store
    @State private var m = CareerModel.shared
    @State private var map = ""
    @State private var back = false
    @State private var end = false

    var body: some View {
        let c = v.career
        let n = c.stats
        let stats: [(String, LocalizedStringKey)] = [("\(n.shifts)", "Shifts driven"), ("\(n.trips)", "Trips"), ("\(n.great_trips)", "First class trips"), (Int((n.metres / 1000).rounded()).formatted(), "Kilometres"), ("\(n.contracts_kept)", "Contracts kept"), (cash(n.earned), "Earned in all")]
        LazyVGrid(columns: [GridItem(.adaptive(minimum: 120), spacing: 16, alignment: .leading)], alignment: .leading, spacing: 14) {
            ForEach(stats.indices, id: \.self) { i in
                VStack(alignment: .leading, spacing: 1) {
                    Text(verbatim: stats[i].0).font(.inter(24, .bold).monospacedDigit())
                    Text(stats[i].1).font(.inter(13)).foregroundStyle(Theme.muted).lineLimit(1)
                }
                .accessibilityElement(children: .combine)
            }
        }
        .padding(.vertical, 6)
        Columns {
            Block(title: "Your days") {
                if c.reports.isEmpty { EmptyState(icon: "clock.arrow.circlepath", text: "Your days are written down here.") }
                Rows(items: Array(c.reports.prefix(40))) { r in
                    Button { m.report = r } label: {
                        HStack(spacing: 12) {
                            if let s = r.shift { LineSign(line: s.line) } else { Image(systemName: "house.fill").foregroundStyle(Theme.muted).frame(width: 42) }
                            Text(verbatim: longDate(r.date)).font(.inter(14)).lineLimit(1)
                            Spacer(minLength: 6)
                            Text(verbatim: r.mark.map { "\(Int($0.rounded()))" } ?? "-").font(.inter(14, .bold).monospacedDigit())
                        }
                        .contentShape(Rectangle())
                    }
                    .buttonStyle(.padPlain)
                }
            }
        } right: {
            Block(title: "This career") {
                Field("Length of a shift", help: String(localized: "From the next roster on.")) {
                    SelectField(options: lengthOptions, selection: shiftLengths.contains { $0.value == "\(c.minutes)" } ? "\(c.minutes)" : "30", onChange: { x in Task { await m.act(store, "minutes", ["minutes": Int(x) ?? 30]) } })
                }
                Field("Work on another map", help: String(localized: "What you learnt here stays with you.")) {
                    HStack(spacing: 8) {
                        SelectField(options: store.mapOptions.filter { $0.value != c.map }, selection: map, onChange: { map = $0 }, placeholder: "Choose a map")
                        Button("Move there") { Task { if await m.act(store, "move", ["map": map]) != nil { map = "" } } }.buttonStyle(.secondary).disabled(map.isEmpty || c.active != nil)
                    }
                }
                Actions {
                    Button { back = true } label: { Label("Take the last day back", systemImage: "clock.arrow.circlepath") }.buttonStyle(.secondary).disabled(!v.can_take_back)
                    Button { end = true } label: { Label("End this career", systemImage: "trash") }.buttonStyle(.destructive)
                }
            }
        }
        .confirm("Take the last day back", isPresented: $back) {
            Button("Take the last day back") { Task { await m.act(store, "take_back") } }
        } message: {
            Text(verbatim: c.reports.first.map { longDate($0.date) } ?? "")
        }
        .confirm("End this career", isPresented: $end) {
            Button("End this career", role: .destructive) { Task { await m.act(store, "abandon") } }
        } message: {
            Text("The page goes back to its beginning. The career file is kept beside the new one, as career-previous.json, and your buses stay in the depot.")
        }
    }
}

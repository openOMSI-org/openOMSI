import SwiftUI

/// Settings → AI Lists (`launcher/ui/js/pages/ai-lists.js`): which vehicles a map's traffic, depots and lines are made of.
struct AiListsView: View {
    @Environment(LauncherStore.self) private var store
    @State private var ai = AiLists.shared
    @State private var tab = "traffic"
    @State private var group = ""
    @State private var line = ""
    @State private var query = ""
    @State private var picking: Pick?
    @State private var resetting = false
    @State private var naming = false
    @State private var name = ""
    @State private var deleting: String?
    @State private var replacing: String?

    /// The map's own lists among the profiles: no name begins with a space.
    private static let own = " map"

    enum Pick: Identifiable {
        case add(AiGroup), replace(AiGroup, Int), newType(AiGroup), type(AiGroup, Int), rule(AiLists.Line)
        var id: String {
            switch self {
            case .add(let g): "add \(g.id)"
            case .replace(let g, let i): "replace \(g.id) \(i)"
            case .newType(let g): "new \(g.id)"
            case .type(let g, let i): "type \(g.id) \(i)"
            case .rule(let l): "rule \(l.name)"
            }
        }
        var title: LocalizedStringKey {
            switch self {
            case .add: "Add a vehicle"
            case .replace: "Replace with"
            case .newType: "Add a type to the depot"
            case .type: "Replace the type with"
            case .rule: "Add a type to the line"
            }
        }
        var buses: Bool {
            switch self {
            case .add, .replace: false
            default: true
            }
        }
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 16) {
            head
            if !ai.error.isEmpty { Notice(text: ai.error, kind: .danger) }
            if ai.map.isEmpty {
                EmptyState(icon: "map", text: "Choose a map")
            } else if ai.loaded {
                Notice(text: ai.layer.isEmpty ? tr("Changes hold on every date of this map. The lists shown are those of {date}.", ["date": ai.date]) : tr("Changes to the cars and depots hold only while the scenario {name} runs; line rules hold on every date. The lists shown are those of {date}.", ["name": ai.layer, "date": ai.date]))
                if ai.dirty { saveBar }
                UnderlineTabs(items: [("traffic", "Traffic"), ("depot", "Depot buses"), ("lines", "Lines")], selection: $tab)
                Group {
                    switch tab {
                    case "depot": depots
                    case "lines": lines
                    default: traffic
                    }
                }
                .disabled(ai.busy)
            } else if ai.error.isEmpty {
                HStack(spacing: 8) { ProgressView().controlSize(.small); Text("Reading the lists…").foregroundStyle(Theme.muted) }
            }
        }
        .task(id: store.choice.date) {
            // (unsaved changes stay with the date they were made on)
            if !ai.dirty { await ai.read(ai.map.isEmpty ? store.choice.map : ai.map, store.choice.date) }
        }
        .task { await ai.readLibrary() }
        .sheet(item: $picking) { p in
            VehiclePicker(ai: ai, title: p.title, buses: p.buses, hint: p.id.hasPrefix("rule") ? "A type the depot does not have yet is added to it with a few buses." : nil) { pick(p, $0) }.launcherSheet(store)
        }
        .sheet(isPresented: $naming) { nameSheet }
        .confirm("Reset the AI lists?", isPresented: $resetting) {
            Button("Reset", role: .destructive) { Task { await ai.resetMap(store) } }
        } message: {
            Text("The map goes back to its own AI lists and line rules. Your changes to this map are deleted.")
        }
        .confirm("Delete this profile?", item: $deleting) { n in
            Button("Delete", role: .destructive) { keep(n, delete: true) }
        } message: { Text(verbatim: $0) }
        .confirm("Replace the unsaved changes?", item: $replacing) { n in
            Button("Replace") { ai.use(n) }
        } message: { _ in Text("The profile takes the place of the changes you have not saved.") }
    }

    private var head: some View {
        Card {
            LabeledRow("Map") {
                SelectField(options: store.lists.maps.map { ($0.file, $0.title) }, selection: ai.map, onChange: { m in Task { await ai.read(m, store.choice.date) } }, placeholder: "Choose a map").disabled(ai.dirty || ai.busy)
            }
            if !ai.scenarios.isEmpty {
                LabeledRow("When") {
                    SelectField(options: [("", String(localized: "Every date (the map)"))] + ai.scenarios.map { ($0, tr("Scenario {name}", ["name": $0])) }, selection: ai.layer, onChange: { l in Task { await ai.read(ai.map, ai.date, l) } }).disabled(ai.dirty || ai.busy)
                }
            }
            if ai.loaded {
                let shown = ai.shown
                LabeledRow("Profile") {
                    SelectField(options: [(Self.own, String(localized: "The map's own lists"))] + ai.profiles.keys.sorted().map { ($0, $0) }, selection: shown.map { $0.isEmpty ? Self.own : $0 } ?? "", onChange: { v in
                        let n = v == Self.own ? "" : v
                        if ai.dirty, ai.shown == nil { replacing = n } else { ai.use(n) }
                    }, placeholder: "Not kept as a profile")
                }
                HStack(spacing: 8) {
                    if ai.edited { Tag(text: String(localized: "This map has your changes"), kind: .accent) }
                    Spacer()
                    if let shown, !shown.isEmpty { icon("trash", "Delete") { deleting = shown } }
                    Button("Save as profile") { name = shown ?? ""; naming = true }.buttonStyle(.launcher(.plain, small: true))
                    Button("Reset the map") { resetting = true }.buttonStyle(.launcher(.danger, small: true)).disabled(!ai.edited || ai.busy)
                }
            }
        }
    }

    private var saveBar: some View {
        HStack(spacing: 8) {
            Text("You have unsaved changes.").font(.inter(14, .medium))
            Spacer()
            Button("Discard") { ai.discard() }.buttonStyle(.secondary)
            Button("Save") { Task { await ai.save(store) } }.buttonStyle(.primary)
        }
        .disabled(ai.busy)
        .padding(14).background(Theme.accentSoft, in: RoundedRectangle(cornerRadius: 10, style: .continuous))
    }

    private var nameSheet: some View {
        let n = name.trimmingCharacters(in: .whitespaces)
        return VStack(alignment: .leading, spacing: 14) {
            Text("Save as profile").font(.inter(17, .semibold))
            Field("Profile name", help: String(localized: "Keeps the cars, depots and line rules shown here under a name, to come back to them with one choice.")) { InputField(prompt: "", text: $name) }
            HStack(spacing: 8) {
                Spacer()
                Button("Cancel") { naming = false }.buttonStyle(.secondary)
                Button(ai.profiles[n] == nil ? "Save" : "Replace") { naming = false; keep(n) }.buttonStyle(.primary).disabled(n.isEmpty)
            }
        }
        .padding(20).frame(minWidth: 380).background(Theme.surface.ignoresSafeArea()).launcherSheet(store)
    }

    private func keep(_ n: String, delete: Bool = false) {
        Task { do { try await ai.keep(n, delete: delete) } catch { store.say(error.localizedDescription, error: true) } }
    }

    // --- cars

    @ViewBuilder
    private var traffic: some View {
        let groups = ai.groups.filter { g in !g.depot && !(!g.vehicles.isEmpty && g.vehicles.allSatisfy { $0.file.lowercased().hasSuffix(".zug") }) }
        if let sel = groups.first(where: { $0.id == group }) ?? groups.first(where: { ai.random.contains($0.id) }) ?? groups.first {
            let random = ai.random.contains(sel.id)
            columns {
                ForEach(groups) { g in
                    ListItem(title: g.name, subtitle: String(localized: ai.random.contains(g.id) ? "Random traffic" : "Used by the timetable or flight paths"), selected: g.id == sel.id) { group = g.id } trailing: { count(g, g.vehicles.count) }
                }
            } main: {
                Card(plainKey(sel.name), hint: random ? "The cars that make up the random traffic of this kind." : "Not part of the random traffic: the timetable or the flight paths use it.", actions: actions(sel, "Add vehicle") { picking = .add(sel) }) {
                    let total = max(sel.vehicles.reduce(0) { $0 + max(0, $1.weight) }, 0.0001)
                    if sel.vehicles.isEmpty { Text("This group has no vehicles: the map takes nothing from it.").foregroundStyle(Theme.muted) }
                    ForEach(Array(sel.vehicles.enumerated()), id: \.offset) { i, v in
                        HStack(spacing: 10) {
                            vehicle(v.file)
                            TextField("", value: Binding(get: { v.weight }, set: { w in ai.edit(sel.id) { if i < $0.vehicles.count { $0.vehicles[i].weight = max(0, w) } } }), format: .number)
                                .textFieldStyle(.plain).multilineTextAlignment(.trailing).padding(.horizontal, 8).frame(width: 64, height: 32).fieldBackground()
                                .help("How often it appears next to the others").accessibilityLabel(Text("How often it appears next to the others"))
                            Text(verbatim: "\(Int((100 * max(0, v.weight) / total).rounded())) %").font(.inter(12.5).monospacedDigit()).foregroundStyle(Theme.muted).frame(width: 48, alignment: .trailing)
                            Button("Replace") { picking = .replace(sel, i) }.buttonStyle(.launcher(.ghost, small: true))
                            icon("trash", "Remove") { ai.edit(sel.id) { $0.vehicles.remove(at: i) } }
                        }
                    }
                }
            }
        } else {
            EmptyState(icon: "car.2.fill", title: "No groups")
        }
    }

    // --- depots

    @ViewBuilder
    private var depots: some View {
        let groups = ai.groups.filter(\.depot)
        if let sel = groups.first(where: { $0.id == group }) ?? groups.first {
            columns {
                ForEach(groups) { g in
                    ListItem(title: g.name, subtitle: g.hof ?? "", selected: g.id == sel.id) { group = g.id } trailing: { count(g, g.typgroups.reduce(0) { $0 + $1.entries.count }) }
                }
            } main: {
                Card(plainKey(sel.name), hint: "The buses of this depot: the timetable draws its buses from here, in proportion to how many of each type there are.", actions: actions(sel, "Add type") { picking = .newType(sel) }) {
                    ForEach(Array(sel.typgroups.enumerated()), id: \.offset) { i, k in
                        DepotType(ai: ai, group: sel, index: i, kind: k) { picking = .type(sel, i) }
                    }
                }
            }
        } else {
            EmptyState(icon: "door.garage.closed", title: "This map has no depot buses", text: "Its timetable buses come from the plain groups of the other tab, or it has no timetable.")
        }
    }

    // --- lines

    @ViewBuilder
    private var lines: some View {
        let all = ai.lines.filter { l in l.groups.contains { n in ai.groups.contains { $0.depot && AiLists.same($0.name, n) } } }
        let shown = all.filter { query.isEmpty || $0.name.localizedCaseInsensitiveContains(query) }
        if all.isEmpty {
            EmptyState(icon: "point.topleft.down.to.point.bottomright.curvepath", title: ai.lines.isEmpty ? "This map has no lines" : "No lines use a depot here")
        } else {
            let sel = shown.first { $0.name == line } ?? shown.first
            columns {
                SearchField(prompt: "Search...", text: $query)
                ForEach(shown) { l in
                    ListItem(title: l.name, subtitle: l.groups.joined(separator: ", "), selected: l.name == sel?.name) { line = l.name } trailing: { if ai.rule(l) != nil { dot } }
                }
            } main: {
                if let sel { rules(sel) } else { EmptyState(icon: "magnifyingglass", title: "Nothing found") }
            }
        }
    }

    private func rules(_ l: AiLists.Line) -> some View {
        let rule = ai.rule(l)
        return Card(plainKey(tr("Line {name}", ["name": l.name])), hint: "Which buses run on this line. The line keeps its tours and times: only the bus changes.",
                    actions: AnyView(Button("Reset line") { ai.setRule(l, nil) }.buttonStyle(.launcher(.ghost, small: true)).disabled(rule == nil))) {
            if l.map_rule == true, rule == nil { Notice(text: String(localized: "The map has rules of its own for this line (a bus type or a fleet number for some of its tours). Choosing one here goes before them.")) }
            Segmented(items: [("map", "As the map has it"), ("only", "Only these types"), ("prefer", "Mostly these types"), ("own", "Its own buses")], selection: rule?.mode ?? "map") { m in
                if m == "map" { ai.setRule(l, nil) } else { ai.setRule(l) { $0.mode = m } }
            }
            if let rule {
                if rule.mode == "prefer" {
                    SliderField(label: "Tours that get one of these types", value: Double(rule.factor) * 100, range: 10 ... 100, step: 5, format: { "\(Int($0.rounded())) %" }) { v in ai.setRule(l) { $0.factor = Float(v / 100) } }
                }
                if rule.mode == "own" {
                    ownBuses(l, rule)
                } else {
                    if rule.types.isEmpty { Text("Add the types this line runs.").foregroundStyle(Theme.muted) }
                    ForEach(rule.types, id: \.self) { f in
                        HStack { vehicle(f); icon("trash", "Remove") { ai.setRule(l) { $0.types.removeAll { $0 == f } } } }
                    }
                    Button { picking = .rule(l) } label: { Label("Add type", systemImage: "plus") }.buttonStyle(.launcher(.primary, small: true))
                }
            } else {
                Text("The buses of this line are drawn from its depot as the map says.").foregroundStyle(Theme.muted)
            }
        }
    }

    @ViewBuilder
    private func ownBuses(_ l: AiLists.Line, _ rule: AiRule) -> some View {
        let numbers = rule.numbers ?? []
        let buses = ai.groups.filter { g in g.depot && l.groups.contains { AiLists.same($0, g.name) } }.flatMap(\.typgroups)
            .flatMap { k in k.entries.map { (number: $0.number.trimmingCharacters(in: .whitespaces), text: [ai.name(k.file), $0.paint].filter { !$0.isEmpty }.joined(separator: ", ")) } }.filter { !$0.number.isEmpty }
        let free = buses.filter { b in !numbers.contains { AiLists.same($0, b.number) } }
        Text("The tours of this line take these buses in this order, with their fleet number, plate and paint. Further tours get other buses of the same types. Numbers and paints are set under Depot buses. On every day they go to the first tours of that day.").font(.inter(13)).foregroundStyle(Theme.muted)
        ForEach(Array(numbers.enumerated()), id: \.offset) { i, n in
            HStack {
                Text(verbatim: n).font(.inter(14, .semibold))
                Text(verbatim: buses.first { AiLists.same($0.number, n) }?.text ?? "").font(.inter(13)).foregroundStyle(Theme.muted)
                Spacer()
                icon("trash", "Remove") { ai.setRule(l) { $0.numbers?.remove(at: i) } }
            }
        }
        SelectField(options: free.map { ($0.number, "\($0.number): \($0.text)") }, selection: "", onChange: { n in ai.setRule(l) { $0.numbers = numbers + [n] } }, placeholder: "Add bus").disabled(free.isEmpty).frame(maxWidth: 360)
    }

    // --- shared

    private func columns<S: View, M: View>(@ViewBuilder side: () -> S, @ViewBuilder main: () -> M) -> some View {
        HStack(alignment: .top, spacing: 16) {
            Card { VStack(spacing: 4) { side() } }.frame(width: 260)
            main().frame(maxWidth: .infinity)
        }
    }

    private func vehicle(_ file: String) -> some View {
        VStack(alignment: .leading, spacing: 1) {
            Text(verbatim: ai.name(file)).font(.inter(14)).lineLimit(1)
            Text(verbatim: file).font(.inter(11.5)).foregroundStyle(Theme.muted).lineLimit(1).truncationMode(.middle)
        }
        .frame(maxWidth: .infinity, alignment: .leading)
    }

    private var dot: some View { Circle().fill(Theme.accent).frame(width: 7, height: 7).help("Changed").accessibilityLabel(Text("Changed")) }

    private func count(_ g: AiGroup, _ n: Int) -> some View {
        HStack(spacing: 8) { if ai.changed(g) { dot }; Text(verbatim: "\(n)").font(.inter(12.5)).foregroundStyle(Theme.muted) }
    }

    private func icon(_ name: String, _ label: LocalizedStringKey, _ action: @escaping () -> Void) -> some View {
        Button(action: action) { Image(systemName: name) }.buttonStyle(.launcher(.ghost, small: true)).help(label).accessibilityLabel(Text(label))
    }

    private func actions(_ g: AiGroup, _ add: LocalizedStringKey, _ action: @escaping () -> Void) -> AnyView {
        AnyView(HStack(spacing: 8) {
            Button("Reset group") { ai.reset(g) }.buttonStyle(.launcher(.ghost, small: true)).disabled(!ai.changed(g))
            Button(action: action) { Label(add, systemImage: "plus") }.buttonStyle(.launcher(.primary, small: true))
        })
    }

    private func pick(_ p: Pick, _ files: [AiVehicle]) {
        guard let first = files.first else { return }
        let path = AiLists.path
        switch p {
        case .replace(let g, let i): ai.edit(g.id) { $0.vehicles[i].file = first.file }
        case .add(let g):
            ai.edit(g.id) { g in for v in files where !g.vehicles.contains(where: { path($0.file) == path(v.file) }) { g.vehicles.append(.init(file: v.file, weight: 1)) } }
        case .type(let g, let i):
            // (a repaint of another model does not exist on this one)
            ai.edit(g.id) { g in
                g.typgroups[i].file = first.file
                for e in g.typgroups[i].entries.indices { g.typgroups[i].entries[e].paint = "" }
            }
        case .newType(let g):
            ai.edit(g.id) { g in for v in files where !g.typgroups.contains(where: { path($0.file) == path(v.file) }) { g.typgroups.append(.init(file: v.file, entries: g.fresh(3))) } }
        case .rule(let l):
            let notes = files.compactMap { v in
                let added = ai.addType(v.file, to: l)
                return added.isEmpty ? nil : tr("{type} was added to {depot}, with a few buses.", ["type": v.name, "depot": added.joined(separator: ", ")])
            }
            if !notes.isEmpty { store.say(notes.joined(separator: " "), error: false) }
        }
    }
}

/// One type of a depot: its buses, each with its number, plate and paint; several can be painted at once.
private struct DepotType: View {
    var ai: AiLists
    var group: AiGroup
    var index: Int
    var kind: AiGroup.Kind
    var replace: () -> Void
    @State private var paints: [String] = []
    @State private var hofs: [String] = []
    @State private var ticked: Set<Int> = []

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            HStack(spacing: 8) {
                Text(verbatim: ai.name(kind.file)).font(.inter(14.5, .semibold)).help(Text(verbatim: kind.file)).frame(maxWidth: .infinity, alignment: .leading)
                SelectField(options: [("", String(localized: "The depot's file"))] + hofs.map { ($0, $0) }, selection: kind.hof ?? "", onChange: { h in edit { $0.hof = h.isEmpty ? nil : h } }).frame(width: 160)
                    .help("The depot file (.hof) the buses of this type show their destinations from")
                Button("Replace type", action: replace).buttonStyle(.launcher(.ghost, small: true))
                Button { reshape { $0.entries += group.fresh(1) } } label: { Label("Add bus", systemImage: "plus") }.buttonStyle(.launcher(.plain, small: true))
                Button { ticked = []; ai.edit(group.id) { $0.typgroups.remove(at: index) } } label: { Image(systemName: "trash") }.buttonStyle(.launcher(.ghost, small: true)).help("Remove").accessibilityLabel(Text("Remove"))
            }
            if kind.entries.isEmpty {
                Text("No bus of this type: it never runs.").font(.inter(13)).foregroundStyle(Theme.muted)
            } else {
                HStack(spacing: 8) {
                    Button("Select all") { ticked = ticked.count == kind.entries.count ? [] : Set(kind.entries.indices) }.buttonStyle(.launcher(.ghost, small: true))
                    if !ticked.isEmpty {
                        Tag(text: "\(ticked.count)", kind: .accent)
                        paint(nil) { p in edit { k in for i in ticked where i < k.entries.count { k.entries[i].paint = p } } }.frame(width: 200)
                        Button("Clear") { ticked = [] }.buttonStyle(.launcher(.ghost, small: true))
                    }
                }
            }
            LazyVStack(spacing: 6) {
                ForEach(Array(kind.entries.enumerated()), id: \.offset) { i, e in
                    HStack(spacing: 8) {
                        Button { ticked.formSymmetricDifference([i]) } label: { Image(systemName: ticked.contains(i) ? "checkmark.square.fill" : "square").foregroundStyle(ticked.contains(i) ? Theme.accent : Theme.muted) }
                            .buttonStyle(.padPlain).accessibilityLabel(Text(verbatim: e.number)).accessibilityAddTraits(ticked.contains(i) ? .isSelected : [])
                        InputField(prompt: "Number", text: text(i, \.number)).frame(width: 90)
                        InputField(prompt: "Plate", text: text(i, \.registration)).frame(width: 120)
                        paint(e.paint) { p in edit { $0.entries[i].paint = p } }
                        if e.from != nil || e.to != nil { Text(verbatim: tr("{from} to {to}", ["from": day(e.from), "to": day(e.to)])).font(.inter(12)).foregroundStyle(Theme.muted) }
                        Button { reshape { $0.entries.remove(at: i) } } label: { Image(systemName: "xmark") }.buttonStyle(.launcher(.ghost, small: true)).help("Remove").accessibilityLabel(Text("Remove"))
                    }
                }
            }
            Divider().overlay(Theme.surface3)
        }
        .task(id: kind.file) {
            let file = kind.file
            ticked = []
            paints = (try? await offMain { try Bridge.api([String].self, "ai_vehicle_paints", ["file": file]) }) ?? []
            hofs = (try? await offMain { try Bridge.api([String].self, "ai_vehicle_hofs", ["file": file]) }) ?? []
        }
    }

    private func edit(_ change: (inout AiGroup.Kind) -> Void) { ai.edit(group.id) { if index < $0.typgroups.count { change(&$0.typgroups[index]) } } }

    /// An edit that adds or removes buses: the ticks would point at others.
    private func reshape(_ change: (inout AiGroup.Kind) -> Void) {
        ticked = []
        edit(change)
    }

    private func text(_ i: Int, _ field: WritableKeyPath<AiGroup.Bus, String>) -> Binding<String> {
        Binding(get: { i < kind.entries.count ? kind.entries[i][keyPath: field] : "" }, set: { v in edit { if i < $0.entries.count { $0.entries[i][keyPath: field] = v } } })
    }

    /// `value` nil: for the ticked buses, nothing chosen yet.
    private func paint(_ value: String?, _ onChange: @escaping (String) -> Void) -> some View {
        let own = value == nil ? "\u{1}" : ""
        return SelectField(options: [(own, String(localized: "Its own paint"))] + paints.map { ($0, $0) }, selection: value ?? "", onChange: { onChange($0 == own ? "" : $0) }, placeholder: "Paint")
    }

    private func day(_ d: Int?) -> String {
        guard let d, d > 0 else { return String(localized: "always") }
        return String(format: "%04d-%02d-%02d", d / 10000, d / 100 % 100, d % 100)
    }
}

private struct VehiclePicker: View {
    @Environment(\.dismiss) private var dismiss
    var ai: AiLists
    var title: LocalizedStringKey
    var buses: Bool
    var hint: LocalizedStringKey?
    var pick: ([AiVehicle]) -> Void
    @State private var query = ""
    @State private var kind = ""
    @State private var chosen: [AiVehicle] = []

    var body: some View {
        let kind = kind.isEmpty ? (buses ? "bus" : "all") : kind
        let words = query.lowercased().split(separator: " ")
        let list = (ai.library ?? []).filter { v in (kind == "all" || v.kind == kind) && words.allSatisfy { "\(v.name) \(v.folder)".lowercased().contains($0) } }
        PickerFrame(title: title) {
            VStack(alignment: .leading, spacing: 10) {
                if let hint { Text(hint).font(.inter(13)).foregroundStyle(Theme.text2) }
                HStack(spacing: 8) {
                    SearchField(prompt: "Search...", text: $query)
                    Segmented(items: buses ? [("bus", "Buses"), ("all", "All")] : [("all", "All"), ("ai", "Cars and lorries"), ("bus", "Buses")], selection: kind) { self.kind = $0 }
                }
                if ai.library == nil { HStack(spacing: 8) { ProgressView().controlSize(.small); Text("Reading the vehicles…").foregroundStyle(Theme.muted) } } else if list.isEmpty { EmptyState(icon: "magnifyingglass", title: "Nothing found") }
                Scroll {
                    LazyVStack(spacing: 4) {
                        ForEach(list) { v in
                            ListItem(title: v.name, subtitle: v.folder, selected: chosen.contains { $0.file == v.file }) {
                                if let i = chosen.firstIndex(where: { $0.file == v.file }) { chosen.remove(at: i) } else { chosen.append(v) }
                            } trailing: { Tag(text: String(localized: v.kind == "bus" ? "Bus" : v.kind == "aircraft" ? "Aircraft" : "AI vehicle")) }
                        }
                    }
                }
            }
            .padding(.horizontal, 20)
        } foot: {
            Spacer()
            Button("Cancel") { dismiss() }.buttonStyle(.secondary)
            Button(chosen.count > 1 ? plainKey(tr("Add the {n} ticked", ["n": "\(chosen.count)"])) : "Use this vehicle") { pick(chosen); dismiss() }.buttonStyle(.primary).disabled(chosen.isEmpty)
        }
    }
}

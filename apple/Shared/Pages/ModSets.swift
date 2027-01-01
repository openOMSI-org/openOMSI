import Observation
import SwiftUI

struct ModSet: Codable, Hashable, Sendable {
    struct Member: Codable, Hashable, Sendable { var id: String; var name: String; var path: String }

    var name: String
    var mods: [Member]
    var map: String
}

struct ModPlan: Decodable {
    var on: [ModEntry]
    var off: [ModEntry]
    var missing: [String]
    var changes: Bool { !on.isEmpty || !off.isEmpty }
}

/// The player's sets of mods, compared with what is installed by `mod-sets.js`.
@MainActor
@Observable
final class ModSetsModel {
    static let shared = ModSetsModel()
    private(set) var sets: [ModSet]?
    private(set) var error: String?
    private(set) var all: ModPlan?
    private(set) var plans: [String: ModPlan] = [:]
    private(set) var offer = Offer()
    private(set) var busy = false
    private var declined: Set<String> = []
    @ObservationIgnored private let js = SharedScript(SharedScript.modSets)

    struct Offer: Decodable { var own: ModSet?; var offMaps: [ModSet] = [] }
    struct Facts: Equatable { var sets: [ModSet]?; var installed: [ModEntry]; var map: String; var lists: UInt64; var declined: Set<String> }

    func facts(_ store: LauncherStore) -> Facts {
        Facts(sets: sets, installed: store.snapshot.mods?.installed ?? [], map: store.choice.map, lists: store.lists.rev, declined: declined)
    }

    func load() async {
        guard sets == nil else { return }
        do {
            sets = try await offMain { try Bridge.api([ModSet].self, "mod_sets_get") }
            error = nil
        } catch {
            self.error = error.localizedDescription
        }
    }

    func compare(_ store: LauncherStore) {
        let installed = text(store.snapshot.mods?.installed ?? [])
        let plan = { (set: ModSet?) in
            try? self.js.decode(ModPlan.self, "(chosen, installed) => JSON.stringify(planOf(JSON.parse(chosen), JSON.parse(installed)))", self.text(set), installed)
        }
        all = plan(nil)
        plans = Dictionary((sets ?? []).compactMap { s in plan(s).map { (s.name, $0) } }) { a, _ in a }
        guard store.snapshot.mods != nil, !store.lists.maps.isEmpty else { return offer = Offer() }
        offer = (try? js.decode(Offer.self, """
        (sets, map, installed, files, skip) => JSON.stringify(offerState({
          sets: JSON.parse(sets), map, installed: JSON.parse(installed), maps: files.map((file) => ({ file })), declined: new Set(skip),
        }))
        """, text(sets ?? []), store.choice.map, installed, store.lists.maps.map(\.file), Array(declined))) ?? Offer()
    }

    private func text<T: Encodable>(_ value: T) -> String {
        (try? JSONEncoder().encode(value)).map { String(decoding: $0, as: UTF8.self) } ?? "null"
    }

    func mapLabel(_ map: String) -> String { js.call("mapLabel", map).string ?? map }

    func decline(_ list: [ModSet]) {
        declined.formUnion(list.compactMap { js.call("offerKey", $0.map, $0.name).string })
    }

    func save(_ list: [ModSet], _ store: LauncherStore) async -> Bool {
        guard let data = try? JSONEncoder().encode(list), let json = try? JSONDecoder().decode(JSON.self, from: data),
              let kept = await store.ask([ModSet].self, "mod_sets_save", ["sets": json.any]) else { return false }
        sets = kept
        return true
    }

    /// Switches the mods, the ones to go first: one may have put its files in the place of another's.
    func apply(_ plan: ModPlan, map: String?, _ store: LauncherStore) async {
        busy = true
        defer { busy = false }
        var failed: [String] = []
        for (m, on) in plan.off.map({ ($0, false) }) + plan.on.map({ ($0, true) }) {
            do { _ = try await offMain { try Bridge.api("mod_set_enabled", ["id": m.id, "on": on]) } } catch { failed.append("\(m.name): \(error.localizedDescription)") }
        }
        if !failed.isEmpty { store.say(failed.joined(separator: "\n"), error: true) }
        store.act("mods")
        store.act("reload")
        while store.snapshot.loading_content { try? await Task.sleep(for: .milliseconds(200)) }
        if let map, let found = store.installedMap(map), found.file != store.choice.map { store.act("select_map", ["file": found.file]) }
    }
}

private struct ModSwitch {
    var name: String
    var plan: ModPlan
    var map: String?

    var changes: String {
        let names = { (list: [ModEntry]) in list.map(\.name).joined(separator: ", ") }
        return [
            name,
            plan.on.isEmpty ? nil : tr("Switched on: {mods}", ["mods": names(plan.on)]),
            plan.off.isEmpty ? nil : tr("Switched off: {mods}", ["mods": names(plan.off)]),
            plan.missing.isEmpty ? nil : tr("No longer installed: {mods}", ["mods": plan.missing.joined(separator: ", ")]),
        ].compactMap { $0 }.joined(separator: "\n\n")
    }
}

/// On the page, not on the card or the offer: a view that shows nothing yet runs no task.
struct ModSetReading: ViewModifier {
    @Environment(LauncherStore.self) private var store

    func body(content: Content) -> some View {
        let model = ModSetsModel.shared
        content
            .task {
                if store.snapshot.mods == nil { store.act("mods") }
                await model.load()
            }
            .onChange(of: model.facts(store), initial: true) { model.compare(store) }
    }
}

private struct ModSwitching: ViewModifier {
    @Environment(LauncherStore.self) private var store
    @Binding var item: ModSwitch?

    func body(content: Content) -> some View {
        content
            .confirm("Mod sets", item: $item) { x in
                Button("Switch") { Task { await ModSetsModel.shared.apply(x.plan, map: x.map, store) } }
            } message: { x in
                Text(verbatim: x.changes)
            }
    }
}

/// The card of the Mods page.
struct ModSetsCard: View {
    @Environment(LauncherStore.self) private var store
    @State private var model = ModSetsModel.shared
    @State private var edit: Edit?
    @State private var deleting: ModSet?
    @State private var switching: ModSwitch?

    private struct Edit: Identifiable { var was: ModSet?; var id: String { was?.name ?? "" } }

    var body: some View {
        let installed = store.snapshot.mods?.installed ?? []
        let busy = model.busy || store.snapshot.mod_busy != nil
        Group {
            if !installed.isEmpty || model.sets?.isEmpty == false {
                Card("Mod sets", hint: "The mods that are on now, saved under a name: one click brings them back and switches the others off.", actions: AnyView(
                    Button { edit = Edit() } label: { Label("Save as a set", systemImage: "plus") }.buttonStyle(.launcher(.plain, small: true)).disabled(model.sets == nil || busy)
                )) {
                    if let e = model.error { Notice(text: e, kind: .danger) }
                    if let sets = model.sets {
                        VStack(spacing: 0) {
                            if let plan = model.all { row(nil, String(localized: "All mods"), installed.count, plan, busy) }
                            ForEach(sets, id: \.name) { s in
                                if let plan = model.plans[s.name] { row(s, s.name, s.mods.count, plan, busy) }
                            }
                        }
                    }
                }
            }
        }
        .modifier(ModSwitching(item: $switching))
        .sheet(item: $edit) { e in ModSetEditor(was: e.was) { edit = nil }.launcherSheet(store) }
        .confirm("Delete this set? The mods themselves stay as they are.", item: $deleting) { s in
            Button("Delete", role: .destructive) { Task { _ = await model.save((model.sets ?? []).filter { $0.name != s.name }, store) } }
        } message: { s in
            Text(verbatim: s.name)
        }
    }

    private func row(_ set: ModSet?, _ name: String, _ count: Int, _ plan: ModPlan, _ busy: Bool) -> some View {
        HStack(spacing: 8) {
            VStack(alignment: .leading, spacing: 2) {
                Text(verbatim: name).font(.inter(14, .medium)).lineLimit(1)
                Text(verbatim: "\(String(localized: "Mods")): \(count)" + (plan.missing.isEmpty ? "" : " - \(tr("No longer installed: {mods}", ["mods": plan.missing.joined(separator: ", ")]))"))
                    .font(.inter(12.5)).foregroundStyle(Theme.muted).fixedSize(horizontal: false, vertical: true)
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            Button { switching = ModSwitch(name: name, plan: plan) } label: {
                if plan.changes { Text("Switch") } else { Label("On", systemImage: "checkmark") }
            }
            .buttonStyle(.launcher(plan.changes ? .plain : .primary, small: true)).disabled(busy || !plan.changes)
            if let set {
                Button { edit = Edit(was: set) } label: { Image(systemName: "pencil") }.buttonStyle(.launcher(.ghost, small: true)).help("Change").accessibilityLabel(Text("Change"))
                Button { deleting = set } label: { Image(systemName: "trash") }.buttonStyle(.launcher(.ghost, small: true)).help("Delete").accessibilityLabel(Text("Delete"))
            }
        }
        .padding(.horizontal, 4).padding(.vertical, 8)
    }
}

private struct ModSetEditor: View {
    @Environment(LauncherStore.self) private var store
    var was: ModSet?
    var close: () -> Void
    @State private var name = ""
    @State private var map = ""

    var body: some View {
        let sets = ModSetsModel.shared.sets ?? []
        let own = name.trimmingCharacters(in: .whitespacesAndNewlines)
        let taken = own.lowercased() != was?.name.lowercased() && sets.contains { $0.name.lowercased() == own.lowercased() }
        let wrong = own.isEmpty || taken
        let now = (store.snapshot.mods?.installed ?? []).filter(\.enabled).map { ModSet.Member(id: $0.id, name: $0.name, path: $0.paths.first ?? "") }
        // (its map may be switched off just now: the set keeps it)
        let gone = map.isEmpty || store.lists.maps.contains { $0.file == map } ? [] : [(value: map, label: ModSetsModel.shared.mapLabel(map))]
        VStack(alignment: .leading, spacing: 14) {
            Text(was.map { plainKey($0.name) } ?? "Save as a set").font(.inter(17, .semibold))
            Field("Name") { InputField(prompt: "", text: $name) }
            if taken { Notice(text: String(localized: "There is a set of this name already."), kind: .warn) }
            Field("Offer it with the map") {
                SelectField(options: [(value: "", label: String(localized: "None"))] + gone + store.lists.maps.map { (value: $0.file, label: $0.title) }, selection: map, onChange: { map = $0 })
            }
            if was != nil {
                Button("Take the mods that are on now") { save(own, now) }.buttonStyle(.launcher(.plain, small: true)).disabled(wrong)
            }
            HStack(spacing: 8) {
                Spacer()
                Button("Cancel", action: close).buttonStyle(.secondary)
                Button("Save") { save(own, was?.mods ?? now) }.buttonStyle(.primary).disabled(wrong)
            }
        }
        .padding(20).frame(minWidth: 360).background(Theme.surface.ignoresSafeArea())
        .overlay(alignment: .top) { StatusToast().padding(12) }
        .onAppear { name = was?.name ?? ""; map = was?.map ?? "" }
    }

    private func save(_ own: String, _ mods: [ModSet.Member]) {
        var sets = ModSetsModel.shared.sets ?? []
        let next = ModSet(name: own, mods: mods, map: map)
        if let i = sets.firstIndex(where: { $0.name == was?.name }) { sets[i] = next } else { sets.append(next) }
        Task { if await ModSetsModel.shared.save(sets, store) { close() } }
    }
}

/// On the Drive page: the set that goes with the chosen map, and the sets that bring back a map that is switched off.
struct ModSetOffer: View {
    @Environment(LauncherStore.self) private var store
    @State private var model = ModSetsModel.shared
    @State private var switching: ModSwitch?

    var body: some View {
        let offer = model.offer
        Group {
            if store.choice.lan_mode != "join", offer.own != nil || !offer.offMaps.isEmpty {
                VStack(alignment: .leading, spacing: 10) {
                    if let own = offer.own {
                        text(tr("The mod set {name} goes with this map.", ["name": own.name]))
                        HStack(spacing: 8) {
                            Button("Switch") { ask(own, map: nil) }.buttonStyle(.launcher(.primary, small: true))
                            Button("Not now") { model.decline([own]) }.buttonStyle(.launcher(.plain, small: true))
                        }
                    }
                    if !offer.offMaps.isEmpty {
                        text(String(localized: "Mod sets for maps that are switched off:"))
                        ForEach(offer.offMaps, id: \.name) { s in
                            Button { ask(s, map: s.map) } label: { Label(label(s), systemImage: "map.fill").lineLimit(1) }.buttonStyle(.launcher(.plain, small: true))
                        }
                        Button("Not now") { model.decline(offer.offMaps) }.buttonStyle(.launcher(.ghost, small: true))
                    }
                }
                .disabled(model.busy)
                .frame(maxWidth: .infinity, alignment: .leading)
                .padding(.horizontal, 14).padding(.vertical, 12)
                .background(Theme.surface2, in: RoundedRectangle(cornerRadius: Theme.radiusSm, style: .continuous))
            }
        }
        .modifier(ModSwitching(item: $switching))
    }

    private func text(_ s: String) -> some View {
        Text(verbatim: s).font(.inter(13.5)).foregroundStyle(Theme.text2).fixedSize(horizontal: false, vertical: true)
    }

    private func label(_ s: ModSet) -> String {
        let map = model.mapLabel(s.map)
        return map.lowercased() == s.name.lowercased() ? s.name : "\(s.name) (\(map))"
    }

    private func ask(_ s: ModSet, map: String?) {
        if let plan = model.plans[s.name] { switching = ModSwitch(name: s.name, plan: plan, map: map) }
    }
}

import Foundation

/// The AI traffic of a map as the launcher's core sends and takes it (`ai_lists.rs`).
struct AiGroup: Codable, Equatable, Identifiable, Sendable {
    var name: String
    var depot = false
    var hof: String?
    var vehicles: [Vehicle] = []
    var typgroups: [Kind] = []

    var id: String { "\(depot ? "d" : "c"):\(name.trimmingCharacters(in: .whitespaces).lowercased())" }

    struct Vehicle: Codable, Equatable, Sendable { var file: String; var weight: Float }
    struct Kind: Codable, Equatable, Sendable { var file: String; var hof: String?; var entries: [Bus] }
    struct Bus: Codable, Equatable, Sendable {
        var number: String
        var registration = ""
        var paint = ""
        var from: Int?
        var to: Int?
    }

    /// `n` buses more for a type, numbered above the depot's largest number.
    func fresh(_ n: Int) -> [Bus] {
        let last = typgroups.flatMap(\.entries).compactMap { Int($0.number.trimmingCharacters(in: .whitespaces)) }.max() ?? 0
        return (0 ..< n).map { Bus(number: "\(last + 1 + $0)") }
    }
}

struct AiRule: Codable, Equatable, Sendable {
    var line: String
    var mode = "only"
    var factor: Float = 1
    var types: [String] = []
    var numbers: [String]? = []
}

struct AiProfile: Codable, Equatable, Sendable {
    var groups: [AiGroup] = []
    var rules: [AiRule] = []
}

struct AiVehicle: Decodable, Identifiable, Sendable {
    var file, name, folder, kind: String
    var id: String { file }
}

private struct AiReply: Decodable, Sendable {
    var date: String
    var layer: String?
    var chrono: [String]?
    var edited: Bool
    var groups: [Shown]
    var defaults: [AiGroup]
    var lines: [AiLists.Line]

    struct Shown: Decodable, Sendable {
        var group: AiGroup
        var random: Bool
        init(from decoder: Decoder) throws {
            group = try AiGroup(from: decoder)
            random = try decoder.container(keyedBy: Keys.self).decodeIfPresent(Bool.self, forKey: .random) ?? false
        }
        enum Keys: CodingKey { case random }
    }
}

/// One map's lists being edited: nothing reaches the map before `save`.
@MainActor
@Observable
final class AiLists {
    /// Unsaved changes stay while another page is open.
    static let shared = AiLists()

    struct Line: Decodable, Identifiable, Sendable {
        var name: String
        var groups: [String]
        var rule: AiRule?
        var map_rule: Bool?
        var id: String { name }
    }

    var map = ""
    var date = ""
    var layer = ""
    var groups: [AiGroup] = []
    var rules: [AiRule] = []
    private(set) var defaults: [AiGroup] = []
    private(set) var random: Set<String> = []
    private(set) var lines: [Line] = []
    private(set) var scenarios: [String] = []
    private(set) var edited = false
    private(set) var loaded = false
    private(set) var busy = false
    private(set) var error = ""
    private(set) var library: [AiVehicle]?
    private(set) var profiles: [String: AiProfile] = [:]
    private var saved = AiProfile()
    private var asked = 0

    var dirty: Bool { groups != saved.groups || rules != saved.rules }

    static func same(_ a: String, _ b: String) -> Bool { a.trimmingCharacters(in: .whitespaces).caseInsensitiveCompare(b.trimmingCharacters(in: .whitespaces)) == .orderedSame }
    static func path(_ f: String) -> String { f.replacingOccurrences(of: "/", with: "\\").trimmingCharacters(in: .whitespaces).lowercased() }

    func read(_ map: String, _ date: String, _ layer: String = "") async {
        asked += 1
        let mine = asked
        if map != self.map { profiles = [:] }
        (self.map, self.date, self.layer, loaded, error) = (map, date, layer, false, "")
        do {
            let r = try await offMain { try Bridge.api(AiReply.self, "ai_lists", ["map": map, "date": date, "layer": layer]) }
            let kept = try? await offMain { try Bridge.api([String: AiProfile].self, "ai_list_profiles", ["map": map]) }
            // (an answer that is not for the latest request is dropped)
            guard mine == asked else { return }
            groups = r.groups.map(\.group)
            rules = r.lines.compactMap(\.rule)
            saved = AiProfile(groups: groups, rules: rules)
            (defaults, lines, scenarios, edited) = (r.defaults, r.lines, r.chrono ?? [], r.edited)
            random = Set(r.groups.filter(\.random).map(\.group.id))
            profiles = kept ?? [:]
            loaded = true
        } catch {
            if mine == asked { self.error = error.localizedDescription }
        }
    }

    func readLibrary() async {
        guard library == nil else { return }
        library = try? await offMain { try Bridge.api([AiVehicle].self, "ai_vehicles") }
    }

    func name(_ file: String) -> String {
        library?.first { Self.path($0.file) == Self.path(file) }?.name ?? Self.path(file).split(separator: "\\").last.map { ($0 as NSString).deletingPathExtension.replacingOccurrences(of: "_", with: " ") } ?? file
    }

    func edit(_ id: String, _ change: (inout AiGroup) -> Void) {
        guard !busy, let i = groups.firstIndex(where: { $0.id == id }) else { return }
        change(&groups[i])
    }

    func changed(_ g: AiGroup) -> Bool { defaults.first { $0.id == g.id } != g }
    func reset(_ g: AiGroup) { if let d = defaults.first(where: { $0.id == g.id }) { edit(g.id) { $0 = d } } }
    func discard() { if !busy { (groups, rules) = (saved.groups, saved.rules) } }

    func rule(_ line: Line) -> AiRule? { rules.first { Self.same($0.line, line.name) } }

    func setRule(_ line: Line, _ change: ((inout AiRule) -> Void)?) {
        guard !busy else { return }
        let i = rules.firstIndex { Self.same($0.line, line.name) }
        guard let change else {
            if let i { rules.remove(at: i) }
            return
        }
        var r = i.map { rules[$0] } ?? AiRule(line: line.name)
        change(&r)
        if let i { rules[i] = r } else { rules.append(r) }
    }

    /// A type for a line; its depots that lack it get a few buses of it. The depots that did.
    func addType(_ file: String, to line: Line) -> [String] {
        guard rule(line)?.types.contains(where: { Self.path($0) == Self.path(file) }) != true else { return [] }
        setRule(line) { $0.types.append(file) }
        return line.groups.filter { name in
            guard let g = groups.first(where: { $0.depot && Self.same($0.name, name) }), !g.typgroups.contains(where: { Self.path($0.file) == Self.path(file) }) else { return false }
            edit(g.id) { $0.typgroups.append(.init(file: file, entries: g.fresh(3))) }
            return true
        }
    }

    // --- profiles

    /// What a profile keeps: the groups that differ from the map's own, and the rules.
    var profile: AiProfile { AiProfile(groups: groups.filter(changed), rules: rules) }

    func with(_ p: AiProfile) -> AiProfile {
        AiProfile(groups: defaults.map { d in p.groups.first { $0.id == d.id } ?? d }, rules: p.rules)
    }

    /// The profile the lists shown are; "" for the map's own, nil for none.
    var shown: String? {
        let now = AiProfile(groups: groups, rules: rules)
        if with(AiProfile()) == now { return "" }
        return profiles.keys.sorted().first { with(profiles[$0]!) == now }
    }

    func use(_ name: String) {
        guard !busy, let p = name.isEmpty ? AiProfile() : profiles[name] else { return }
        let next = with(p)
        (groups, rules) = (next.groups, next.rules)
    }

    /// Keeps the lists shown as `name`, or deletes that profile.
    func keep(_ name: String, delete: Bool = false) async throws {
        var args: [String: Any] = ["map": map, "name": name]
        if !delete { args["profile"] = try plain(profile) }
        nonisolated(unsafe) let sent = args
        profiles = try await offMain { try Bridge.api([String: AiProfile].self, "ai_list_profiles", sent) }
    }

    // --- the map's files

    func save(_ store: LauncherStore) async {
        await work(store, "ai_lists_save", { ["map": map, "date": date, "layer": layer, "groups": try plain(groups), "rules": try plain(rules)] }) { r in
            (r["groups"]?.double ?? 0) + (r["rules"]?.double ?? 0) > 0 ? String(localized: "Saved. The next game you start uses these lists.") : String(localized: "Saved: the map has its own lists again.")
        }
    }

    func resetMap(_ store: LauncherStore) async {
        await work(store, "ai_lists_reset", { ["map": map, "layer": layer] }) { _ in
            layer.isEmpty ? String(localized: "The map has its own lists again.") : String(localized: "The scenario has the lists of the map again.")
        }
    }

    private func work(_ store: LauncherStore, _ cmd: String, _ args: () throws -> [String: Any], _ done: (JSON) -> String) async {
        guard !busy else { return }
        busy = true
        defer { busy = false }
        do {
            nonisolated(unsafe) let sent = try args()
            let r = try await offMain { try Bridge.api(JSON.self, cmd, sent) }
            store.say(done(r), error: false)
            await read(map, date, layer)
        } catch {
            store.say(error.localizedDescription, error: true)
        }
    }

    private func plain<T: Encodable>(_ v: T) throws -> Any { try JSONSerialization.jsonObject(with: JSONEncoder().encode(v)) }
}

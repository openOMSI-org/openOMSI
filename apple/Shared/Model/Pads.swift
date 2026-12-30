import Foundation

/// A saved controller, as `controllers_load` sends it. It is changed by the web launcher's own
/// functions (`controller-model.js`), so a field unknown here is kept.
struct PadDevice: Identifiable, Equatable {
    var raw: JSON

    var name: String { raw["name"]?.string ?? "" }
    var guid: String? { raw["guid"]?.string }
    var id: String { Pads.key(name, guid) }
    var latching: [Int] { raw["latching"]?.list.compactMap(\.int) ?? [] }
    var forces: [Double] { let f = raw["ff_scale"]?.list.compactMap(\.double) ?? []; return f.count == 2 ? f : [1, 1] }
    var feedback: Bool { raw["ff_invert"]?.bool != nil || tuned || forces != [1, 1] }
    var tuned: Bool { if case .object = raw["ff_tune"] { return true } else { return false } }
    var steers: Bool { axes.contains { $0.use == 0 } }

    struct Axis: Equatable { var use: Int; var reversed: Bool; var flags: Int }
    var axes: [Axis] {
        (raw["axes"]?.list ?? []).map(\.list).map { $0.count > 2 ? Axis(use: $0[0].int ?? -1, reversed: $0[1].bool == true, flags: $0[2].int ?? 0) : Axis(use: -1, reversed: false, flags: 0) }
    }

    /// Button by button: its first action, and whether that is told every frame.
    var buttons: [(action: String, continuous: Bool)] {
        (raw["buttons"]?.list ?? []).map(\.list).map { ($0.first?.string ?? "", $0.count > 1 && $0[1].string == "1") }
    }

    var more: [(button: Int, action: String)] {
        (raw["more"]?.list ?? []).map(\.list).compactMap { p in p.count > 1 ? p[0].int.map { ($0, p[1].string ?? "") } : nil }
    }

    func actions(_ n: Int) -> [String] {
        let b = buttons
        return ((n < b.count ? [b[n].action] : []) + more.filter { $0.button == n }.map(\.action)).filter { !$0.isEmpty }
    }

    /// Every action given, with its buttons.
    var given: [(action: String, buttons: [Int])] {
        var out: [(action: String, buttons: [Int])] = []
        for (n, a) in buttons.enumerated().map({ ($0.offset, $0.element.action) }) + more.map({ ($0.button, $0.action) }) where !a.isEmpty {
            if let i = out.firstIndex(where: { $0.action.caseInsensitiveCompare(a) == .orderedSame }) {
                if !out[i].buttons.contains(n) { out[i].buttons.append(n) }
            } else {
                out.append((a, [n]))
            }
        }
        return out
    }
}

/// The game controllers, saved and connected: read from the game's service while the page is open.
@MainActor
@Observable
final class Pads {
    static let shared = Pads()
    nonisolated static let hats = 128

    struct Connected: Decodable, Equatable, Sendable {
        var name: String
        var guid: String?
        var axes: [[Double]]
        var buttons: Int
        var gamepad: Bool
        var ff: Bool
        var ff_inverted: Bool?
        var buttons_only: Bool?
        var pad: String?
        var auto: Auto?
        struct Auto: Decodable, Equatable, Sendable { var device: JSON; var what: String }

        func value(_ axis: Int) -> Double? { axes.first { $0.count > 1 && Int($0[0]) == axis }?[1] }
    }

    struct PadButton: Decodable, Sendable {
        var action: String
        var held: String?
        var xbox: String
        var ps4: String
        var ps5: String
    }

    struct Entry: Identifiable {
        var saved: PadDevice?
        var live: Connected?
        var name: String { saved?.name ?? live?.name ?? "" }
        var guid: String? { saved == nil ? live?.guid : saved?.guid }
        var id: String { Pads.key(name, guid ?? live?.guid) }

        enum Kind { case pad, buttons, wheel }
        var kind: Kind {
            if live?.gamepad == true { return .pad }
            if live?.buttons_only == true { return .buttons }
            if let saved, live == nil, saved.axes.allSatisfy({ $0.use < 0 }), saved.buttons.contains(where: { !$0.action.isEmpty }) { return .buttons }
            return .wheel
        }
    }

    struct Press: Equatable { var name: String; var button: Int; var guid: String?; var at = Date() }

    private(set) var devices: [PadDevice] = []
    private(set) var connected: [Connected] = []
    private(set) var loaded = false
    private(set) var error = ""
    private(set) var fileError = ""
    private(set) var path = ""
    private(set) var padButtons: [PadButton] = []
    private(set) var press: Press?
    private(set) var saving = false
    /// The force feedback test holds the device: nothing else may ask for it.
    var paused = false
    @ObservationIgnored var off: [String] = []
    @ObservationIgnored private var save: Task<Void, Never>?
    @ObservationIgnored private weak var store: LauncherStore?

    private var js: SharedScript { GameActions.script }

    nonisolated static func key(_ name: String, _ guid: String?) -> String {
        guid.map { "\(name)\u{0}\($0.trimmingCharacters(in: .whitespaces).lowercased())" } ?? name
    }

    var entries: [Entry] {
        let saved = devices.map { d in Entry(saved: d, live: match(connected, d.name, d.guid) { ($0.name, $0.guid) }) }
        return saved + connected.filter { c in device(c.name, c.guid) == nil }.map { Entry(saved: nil, live: $0) }
    }

    func device(_ name: String, _ guid: String?) -> PadDevice? { match(devices, name, guid) { ($0.name, $0.guid) } }
    func live(_ name: String, _ guid: String?) -> Connected? { match(connected, name, guid) { ($0.name, $0.guid) } }

    /// `findMatch` of `device-match.js` over a list of anything named.
    private func match<T>(_ list: [T], _ name: String, _ guid: String?, _ of: (T) -> (String, String?)) -> T? {
        let plain: [[String: Any]] = list.enumerated().map { i, x in ["i": i, "name": of(x).0, "guid": of(x).1 ?? NSNull()] }
        return js.call("findMatch", plain, name, guid ?? NSNull())["i"]?.int.map { list[$0] }
    }

    func isFor(_ p: Press, _ name: String, _ guid: String?) -> Bool {
        js.call("pressFor", name, guid ?? NSNull(), p.name, p.guid ?? NSNull()).bool == true
    }

    func isOff(_ name: String) -> Bool { off.contains { js.call("namesMatch", $0, name).bool == true } }

    /// Waits for a change not written yet, before the file it goes to is another one.
    func settle() async { await save?.value }

    func load() async {
        struct Reply: Decodable, Sendable { var devices: [JSON]; var path: String?; var error: String?; var pad_buttons: [PadButton]? }
        await settle()
        do {
            let r = try await offMain { try Bridge.api(Reply.self, "controllers_load") }
            devices = r.devices.map { PadDevice(raw: $0) }
            path = r.path ?? ""
            fileError = r.error ?? ""
            padButtons = r.pad_buttons ?? []
            error = ""
            loaded = true
        } catch {
            self.error = error.localizedDescription
        }
    }

    struct UntestedWheel: Equatable { var name: String; var key: String }
    @ObservationIgnored private var looked: Task<[JSON], Never>?

    /// A connected wheel whose force feedback direction nobody has tested (`wheel-direction.js`).
    /// Looking opens every controller, so it is done once.
    func untestedWheel(_ store: LauncherStore, later: [String]) async -> UntestedWheel? {
        guard store.snapshot.root_ok, store.snapshot.instances.isEmpty else { return nil }
        struct State: Decodable, Sendable { var connected: [JSON]? }
        struct Saved: Decodable, Sendable { var devices: [JSON]; var error: String? }
        let off = (store.setting("ctrl_off")?.string ?? "").split(separator: "|").map(String.init)
        let look = looked ?? Task {
            for _ in 0 ..< 3 {
                let s = try? await offMain { try Bridge.api(State.self, "controllers_state", ["off": off, "idle": true]) }
                if let found = s?.connected, !found.isEmpty { return found }
                try? await Task.sleep(for: .milliseconds(400))
            }
            return []
        }
        let first = looked == nil
        looked = look
        let live = await look.value
        if first, store.page != .controls { _ = try? await offMain { try Bridge.api("controllers_release") } }
        guard !live.isEmpty, let saved = try? await offMain({ try Bridge.api(Saved.self, "controllers_load") }), saved.error == nil else { return nil }
        let found = js.call("wheelToTest", live.map(\.any), saved.devices.map(\.any), store.snapshot.settings.mapValues(\.any), later)
        return found["name"]?.string.map { UntestedWheel(name: $0, key: found["key"]?.string ?? $0) }
    }

    func run(_ store: LauncherStore) async {
        self.store = store
        struct State: Decodable, Sendable { var connected: [Connected]?; var pressed: [[JSON]]? }
        await load()
        while !Task.isCancelled {
            var wait = 50
            if paused {
                wait = 200
            } else {
                let off = off
                if let s = try? await offMain({ try Bridge.api(State.self, "controllers_state", ["off": off]) }) {
                    if connected != s.connected ?? [] { connected = s.connected ?? [] }
                    if let p = s.pressed?.last, p.count > 1, let n = p[1].int { press = Press(name: p[0].string ?? "", button: n, guid: p.count > 2 ? p[2].string : nil) }
                    setUpNew()
                } else {
                    wait = 2000
                }
            }
            try? await Task.sleep(for: .milliseconds(wait))
        }
        _ = try? await Task.detached { try Bridge.api("controllers_release") }.value
    }

    /// A wheel or pedals nobody set up is set up from its axes at rest, as the game does.
    private func setUpNew() {
        guard loaded, fileError.isEmpty, !paused else { return }
        for c in connected {
            guard let auto = c.auto, device(c.name, c.guid) == nil, !isOff(c.name) else { continue }
            devices.append(PadDevice(raw: auto.device))
            keep()
            store?.say(tr("{name} was set up by itself ({what}). Check it below and change what is wrong.", ["name": c.name, "what": auto.what]), error: false)
        }
    }

    @discardableResult
    func add(_ name: String, _ guid: String?) -> PadDevice {
        if let d = device(name, guid) { return d }
        var raw = js.call("newDevice", name)
        if let guid { raw["guid"] = .string(guid) }
        if let l = live(name, guid), !l.gamepad, l.axes.count > 1, l.value(0) != nil, var axes = raw["axes"]?.list {
            axes[0] = .array([.number(0), .bool(false), .number(0)])
            raw["axes"] = .array(axes)
        }
        let d = PadDevice(raw: raw)
        devices.append(d)
        keep()
        return d
    }

    func remove(_ d: PadDevice) {
        devices.removeAll { $0.id == d.id }
        keep()
    }

    func set(_ d: PadDevice, _ raw: JSON) {
        guard case .object = raw, let i = devices.firstIndex(where: { $0.id == d.id }) else { return }
        devices[i].raw = raw
        keep()
    }

    /// Changes `d` by a function of `controller-model.js`: `(device, ...args) → device`.
    func change(_ d: PadDevice, _ function: String, _ a: Any, _ b: Any? = nil) {
        set(d, b.map { js.call(function, d.raw.any, a, $0) } ?? js.call(function, d.raw.any, a))
    }

    func setAxis(_ d: PadDevice, _ k: Int, _ axis: PadDevice.Axis) {
        var raw = d.raw
        guard var axes = raw["axes"]?.list, k < axes.count else { return }
        axes[k] = .array([.number(Double(axis.use)), .bool(axis.reversed), .number(Double(axis.flags))])
        raw["axes"] = .array(axes)
        set(d, raw)
    }

    func setForce(_ d: PadDevice, _ i: Int, _ v: Double) {
        var raw = d.raw
        var f = d.forces
        f[i] = v
        raw["ff_scale"] = .array(f.map { .number($0) })
        set(d, raw)
    }

    func set(_ d: PadDevice, _ field: String, _ v: JSON) {
        var raw = d.raw
        raw[field] = v
        set(d, raw)
    }

    private func keep() {
        let before = save
        before?.cancel()
        saving = true
        save = Task {
            await before?.value
            try? await Task.sleep(for: .milliseconds(400))
            guard !Task.isCancelled else { return }
            nonisolated(unsafe) let list = devices.map(\.raw.any)
            do {
                _ = try await offMain { try Bridge.api("controllers_save", ["devices": list]) }
            } catch {
                store?.say(tr("Not saved: {e}", ["e": error.localizedDescription]), error: true)
            }
            if !Task.isCancelled { saving = false }
        }
    }
}

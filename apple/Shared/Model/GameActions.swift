import Foundation

/// The names of the game's actions: those both launchers know (`action-names.js`), then what the
/// installed buses call their own triggers, read by the game's service.
@MainActor
@Observable
final class GameActions {
    static let shared = GameActions()
    static let script = SharedScript(SharedScript.controllers)

    private(set) var labels: [String: String] = [:]
    private(set) var found: [String] = []
    @ObservationIgnored private var stamp = ""

    private struct Reply: Decodable, Sendable {
        var labels: [String: String]?
        var options: [Option]?
        var stamp: String?
        var scan: Scan?
        struct Option: Decodable, Sendable { var action: String; var label: String }
        struct Scan: Decodable, Sendable { var complete: Bool? }
    }

    /// Reads the buses' triggers, more of them as the service finds them, until the task that asked ends.
    func load(_ bindings: KeyLists, scan: Bool) async {
        let vehicles = bindings.vehicles.map(\.action)
        let lang = Locale.current.language.languageCode?.identifier ?? "en"
        while !Task.isCancelled {
            let have = stamp
            guard let r = try? await offMain({
                try Bridge.api(Reply.self, "keyboard_actions", ["lang": lang, "vehicles": vehicles, "catalog": true, "scan": scan, "have": have])
            }) else { return }
            for (a, l) in r.labels ?? [:] where !l.isEmpty { labels[a.lowercased()] = l }
            if let options = r.options {
                for o in options { labels[o.action.lowercased()] = o.label }
                found = options.map(\.action)
                stamp = r.stamp ?? ""
            }
            if r.scan?.complete == true || !scan { return }
            try? await Task.sleep(for: .seconds(1))
        }
    }
}

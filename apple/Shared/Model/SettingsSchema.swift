import Foundation
import JavaScriptCore

/// The settings of the other systems' launcher (`launcher/ui/js/pages/settings-*.js`), read as they
/// are: a setting added there is here too. `settings-native.js` answers the page as data.
@MainActor
final class SettingsSchema {
    static let shared = SettingsSchema()

    struct Named: Decodable, Identifiable {
        var id: String
        var label: String
    }

    struct Row: Decodable, Identifiable {
        var index: Int
        var id: String
        var type: String
        var key: String
        var label: String
        var help: String
        var path: String
        var control: Bool
        var warn: String?
        var options: [[String]]?
        var choices: Bool?
        var value: String?
        var on: Bool?
        var number: Double?
        var min: Double?
        var max: Double?
        var step: Double?
        var placeholder: String?
        var check: String?
        var controls: Int?
    }

    struct Page: Decodable {
        var tabs: [Named] = []
        var groups: [Named] = []
        var tab = ""
        var group = ""
        var favourites: [String]? = []
        var rows: [Row] = []
    }

    private let native = SharedScript(SharedScript.settings).value("nativeSettings")

    func page(_ settings: [String: JSON], _ env: [String: Any], _ view: [String: Any]) -> Page {
        guard let v = native?.invokeMethod("page", withArguments: [settings.mapValues(\.any), env, view]), v.isObject,
              let object = v.toObject(), let data = try? JSONSerialization.data(withJSONObject: object)
        else { return Page() }
        do { return try JSONDecoder().decode(Page.self, from: data) } catch {
            NSLog("settings: %@", "\(error)")
            return Page()
        }
    }

    func change(_ row: Row, _ settings: [String: JSON], _ value: Any) -> [String: Any] {
        native?.invokeMethod("change", withArguments: [row.index, settings.mapValues(\.any), value])?.toDictionary() as? [String: Any] ?? [:]
    }

    func format(_ row: Row, _ value: Double) -> String {
        native?.invokeMethod("format", withArguments: [row.index, value])?.toString() ?? ""
    }

    func star(_ kept: String, _ id: String) -> String {
        native?.invokeMethod("star", withArguments: [kept, id])?.toString() ?? kept
    }

    /// A setting's name and what the page calls this value of it.
    func name(_ key: String, _ value: JSON?) -> (label: String, value: String) {
        let v = native?.invokeMethod("name", withArguments: [key, value?.any ?? NSNull()])?.toDictionary()
        return (v?["label"] as? String ?? key, v?["value"] as? String ?? "")
    }
}

import Foundation
import JavaScriptCore

/// Files of the other systems' launcher (`launcher/ui/js`), run as they are for what they work out.
final class SharedScript {
    // shortcut: read as one script, without modules; an import over several lines or two files with a name in common need a real loader
    static let settings = ["settings-values", "settings-schema", "settings-layout", "settings-native"]
    static let controllers = ["device-match", "dead-zones", "action-names", "controller-model", "wheel-to-test"]
    static let network = ["tour-lists", "network"]
    static let career = ["career-text", "career-model", "company-model", "shared-company-model"]

    static let duty = ["tour-lists", "random-duty", "roster"]
    static let modSets = ["mod-sets"]

    private let context = JSContext()

    init(_ files: [String]) {
        context?.exceptionHandler = { _, e in NSLog("launcher script: %@", e?.toString() ?? "?") }
        let translate: @convention(block) (String, JSValue) -> String = { key, vars in
            (vars.isObject ? vars.toDictionary() ?? [:] : [:]).reduce(NSLocalizedString(key, comment: "")) {
                $0.replacingOccurrences(of: "{\($1.key)}", with: "\($1.value)")
            }
        }
        context?.setObject(translate, forKeyedSubscript: "t" as NSString)
        let source = files.compactMap { name in
            Bundle.main.url(forResource: name, withExtension: "js").flatMap { try? String(contentsOf: $0, encoding: .utf8) }
        }
        context?.evaluateScript(source.joined(separator: "\n").replacing(#/(?m)^import .*$/#, with: "").replacing(#/(?m)^export /#, with: ""))
    }

    func value(_ name: String) -> JSValue? { context?.evaluateScript(name) }

    /// The answer of the function `name`; null when it gave none.
    func call(_ name: String, _ args: Any...) -> JSON { call(name, with: args) }
    func call(_ name: String, with args: [Any]) -> JSON { Self.json(value(name)?.call(withArguments: args)) }

    /// The answer of `function`, which gives it as JSON text.
    func decode<T: Decodable>(_ type: T.Type, _ function: String, _ args: Any...) throws -> T {
        let text = value(function)?.call(withArguments: args)?.toString() ?? ""
        return try JSONDecoder().decode(T.self, from: Data(text.utf8))
    }

    func read(_ name: String) -> JSON { Self.json(value(name)) }

    private static func json(_ v: JSValue?) -> JSON {
        guard let v, !v.isUndefined, !v.isNull, let object = v.toObject(),
              let data = try? JSONSerialization.data(withJSONObject: object, options: .fragmentsAllowed)
        else { return .null }
        return (try? JSONDecoder().decode(JSON.self, from: data)) ?? .null
    }
}

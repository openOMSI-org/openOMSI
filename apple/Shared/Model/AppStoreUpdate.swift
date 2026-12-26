import Foundation
import StoreKit

enum AppStoreUpdate {
    struct Lookup: Decodable {
        struct App: Decodable {
            var trackId: Int
            var version: String
            var minimumOsVersion: String
        }
        var results: [App]
    }

    #if os(iOS)
    private static let entity = "software"
    #else
    // (`macSoftware` answers with the iPhone version of an app that is on both stores)
    private static let entity = "desktopSoftware"
    #endif

    /// The App Store page, when the store has a newer version that this device can install.
    static func page() async -> URL? {
        // (TestFlight and sideloaded copies are not from the store)
        guard case .verified(let app)? = try? await AppTransaction.shared, app.environment == .production,
              let url = URL(string: "https://itunes.apple.com/lookup?bundleId=\(app.bundleID)&entity=\(entity)"),
              let (data, _) = try? await URLSession.shared.data(for: URLRequest(url: url, cachePolicy: .reloadIgnoringLocalCacheData))
        else { return nil }
        let os = ProcessInfo.processInfo.operatingSystemVersion
        return page(lookup: data, installed: app.appVersion, system: "\(os.majorVersion).\(os.minorVersion).\(os.patchVersion)")
    }

    static func page(lookup: Data, installed: String, system: String) -> URL? {
        guard let app = try? JSONDecoder().decode(Lookup.self, from: lookup).results.first,
              app.version.compare(installed, options: .numeric) == .orderedDescending,
              app.minimumOsVersion.compare(system, options: .numeric) != .orderedDescending
        else { return nil }
        return URL(string: "itms-apps://apps.apple.com/app/id\(app.trackId)")
    }
}

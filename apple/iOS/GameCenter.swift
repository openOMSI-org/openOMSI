import GameKit
import UIKit

/// The player's achievements on Game Center: the game library works out how far each one is
/// (`crates/omsi-launcher-core/src/achievements.rs`), this only passes it on.
@MainActor
final class GameCenter {
    static let shared = GameCenter()

    /// Game Center's sign-in, kept until the player asks for their achievements.
    private var signIn: UIViewController?
    private var showWhenSignedIn = false
    private var problem: String?

    func start() {
        GKLocalPlayer.local.authenticateHandler = { controller, error in
            Task { @MainActor in GameCenter.shared.answered(controller, error) }
        }
    }

    private func answered(_ controller: UIViewController?, _ error: Error?) {
        signIn = controller
        problem = error?.localizedDescription
        guard controller == nil else { return }
        if GKLocalPlayer.local.isAuthenticated {
            report()
            if showWhenSignedIn { show() }
        }
        showWhenSignedIn = false
    }

    /// Sends what went further than Game Center has it (sent again, a finished achievement
    /// would show its banner again).
    func report() {
        guard GKLocalPlayer.local.isAuthenticated else { return }
        Task {
            do {
                let progress = try await Task.detached { try Bridge.api([String: Double].self, "achievements") }.value
                let known = Dictionary(try await GKAchievement.loadAchievements().map { ($0.identifier, $0.percentComplete) }, uniquingKeysWith: max)
                let news = progress.filter { $0.value > known[$0.key] ?? 0 }.map { id, percent in
                    let a = GKAchievement(identifier: id)
                    a.percentComplete = percent
                    a.showsCompletionBanner = true
                    return a
                }
                if !news.isEmpty { try await GKAchievement.report(news) }
            } catch {
                NSLog("openOMSI: Game Center: \(error.localizedDescription)")
            }
        }
    }

    func show() {
        if GKLocalPlayer.local.isAuthenticated {
            GKAccessPoint.shared.trigger(state: .achievements) {}
            return
        }
        showWhenSignedIn = signIn != nil
        let alert = UIAlertController(title: "Game Center", message: problem, preferredStyle: .alert)
        alert.addAction(UIAlertAction(title: "OK", style: .default))
        GameHost.shared.launcherWindow?.rootViewController?.present(signIn ?? alert, animated: true)
    }
}

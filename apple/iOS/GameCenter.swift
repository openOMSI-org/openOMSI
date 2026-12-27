import GameKit
import UIKit

/// The player's achievements and scores on Game Center: the game library works them out
/// (`crates/omsi-launcher-core/src/achievements.rs`), this only passes them on.
@MainActor
final class GameCenter {
    static let shared = GameCenter()

    /// Game Center's sign-in, kept until the player asks for Game Center.
    private var signIn: UIViewController?
    private var showWhenSignedIn = false
    private var problem: String?
    private var reporting: Task<Void, Never>?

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

    func report() {
        // (not a drive saved half way in the background: its end sends it again)
        guard GKLocalPlayer.local.isAuthenticated, GameHost.shared.gameWindow == nil else { return }
        let before = reporting
        reporting = Task {
            await before?.value
            do { try await sendAchievements() } catch { NSLog("openOMSI: Game Center achievements: \(error.localizedDescription)") }
            do { try await sendScores() } catch { NSLog("openOMSI: Game Center leaderboards: \(error.localizedDescription)") }
        }
    }

    /// Sends what went further than Game Center has it (sent again, a finished achievement
    /// would show its banner again).
    private func sendAchievements() async throws {
        let progress = try await Task.detached { try Bridge.api([String: Double].self, "achievements") }.value
        let known = Dictionary(try await GKAchievement.loadAchievements().map { ($0.identifier, $0.percentComplete) }, uniquingKeysWith: max)
        let news = progress.filter { $0.value > known[$0.key] ?? 0 }.map { id, percent in
            let a = GKAchievement(identifier: id)
            a.percentComplete = percent
            a.showsCompletionBanner = true
            return a
        }
        if !news.isEmpty { try await GKAchievement.report(news) }
    }

    private func sendScores() async throws {
        let now = Int(Date().timeIntervalSince1970)
        guard let week = try await GKLeaderboard.loadLeaderboards(IDs: nil).first(where: { $0.type == .recurring })?.startDate else { return }
        let range = ["week": Int(week.timeIntervalSince1970), "after": UserDefaults.standard.integer(forKey: "scoresSentUntil")]
        let scores = try await Task.detached { try Bridge.api([String: Int].self, "leaderboard_scores", range) }.value
        // (downwards, so that `on_time` goes last: sent, no failure after it has it sent twice)
        for (id, score) in scores.sorted(by: { $0.key > $1.key }) {
            try await GKLeaderboard.submitScore(score, context: 0, player: GKLocalPlayer.local, leaderboardIDs: [id])
        }
        UserDefaults.standard.set(now, forKey: "scoresSentUntil")
    }

    func show() {
        if GKLocalPlayer.local.isAuthenticated {
            GKAccessPoint.shared.trigger(state: .dashboard) {}
            return
        }
        showWhenSignedIn = signIn != nil
        let alert = UIAlertController(title: "Game Center", message: problem, preferredStyle: .alert)
        alert.addAction(UIAlertAction(title: "OK", style: .default))
        GameHost.shared.launcherWindow?.rootViewController?.present(signIn ?? alert, animated: true)
    }
}

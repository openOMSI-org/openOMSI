import CoreMotion
import SwiftUI
import UIKit
import UniformTypeIdentifiers

/// What the game asks of the app (`crates/omsi-app/src/apple.rs`): its window on the scene,
/// the motion sensor for tilt steering, the haptic engine, the clipboard and the browser.
@MainActor
final class GameHost {
    static let shared = GameHost()

    let store = LauncherStore()
    weak var scene: UIWindowScene?
    weak var launcherWindow: UIWindow?
    /// The game's window while it is on the scene.
    weak var gameWindow: UIWindow?

    /// Asks the screen for its full refresh rate while the game runs: a ProMotion iPhone
    /// shows a Metal layer's frames at 60 Hz unless something on screen asks for more.
    private var refresh: CADisplayLink?
    private var wantedRate = 60
    private var wantedShort = false
    private let motion = CMMotionManager()
    private var tiltValue: Float = 0
    private var tiltSeen = false

    func attach(_ view: UIView) {
        guard let w = view.window else { return }
        if let scene { w.windowScene = scene; w.frame = scene.coordinateSpace.bounds }
        w.windowLevel = .normal + 1
        w.backgroundColor = .black
        w.isHidden = false
        w.makeKeyAndVisible()
        gameWindow = w
        launcherWindow?.isHidden = true
        PadFocus.shared.listen(false)
        store.starting = false
        UIApplication.shared.isIdleTimerDisabled = true
        if refresh == nil {
            let link = CADisplayLink(target: GameHost.Tick.shared, selector: #selector(Tick.tick(_:)))
            link.add(to: .main, forMode: .common)
            refresh = link
            frameRate(wantedRate, short: wantedShort)
        }
    }

    /// (a display link holds its target strongly: a plain object, not the host)
    final class Tick: NSObject {
        static let shared = Tick()
        @objc func tick(_ link: CADisplayLink) {
            Beat.lock.lock()
            Beat.at = link.timestamp
            Beat.period = link.targetTimestamp - link.timestamp
            Beat.lock.unlock()
        }
    }

    /// The screen's last refresh (CACurrentMediaTime seconds) and the time to the next, for
    /// the game's frame limiter on its own thread.
    enum Beat {
        static let lock = NSLock()
        nonisolated(unsafe) static var at: Double = 0
        nonisolated(unsafe) static var period: Double = 0
    }

    /// The game's frame limit (0: none): the screen refreshes at that rate, or at its
    /// fastest without one. A 60 fps limit on a 120 Hz screen woke off the screen's beat
    /// and showed frames for 8, then 25 ms.
    func frameRate(_ fps: Int, short: Bool) {
        wantedRate = fps
        wantedShort = short
        guard let refresh else { return }
        let top = Float(UIScreen.main.maximumFramesPerSecond)
        let rate = fps > 0 ? min(Float(fps), top) : top
        // (a chip short of a limit that divides the screen's rate has the screen at its
        // fastest: a frame a little late shows one short refresh later, not a whole frame of
        // the limit later; the limiter keeps to the screen's beat. A chip that keeps up
        // shows evener at the limit's own rate.)
        let screen = short && fps > 0 && top.truncatingRemainder(dividingBy: rate) == 0 ? top : rate
        refresh.preferredFrameRateRange = CAFrameRateRange(minimum: min(30, rate), maximum: screen, preferred: screen)
    }

    func detach(_ view: UIView) {
        refresh?.invalidate()
        refresh = nil
        if let w = view.window {
            w.isHidden = true
            w.windowScene = nil
        }
        gameWindow = nil
        showLauncher()
    }

    func showLauncher() {
        UIApplication.shared.isIdleTimerDisabled = false
        launcherWindow?.isHidden = false
        launcherWindow?.makeKeyAndVisible()
        PadFocus.shared.listen(true)
        if !store.ready { store.open() }
        store.gameEnded()
        GameCenter.shared.report()
    }

    // --- tilt steering ---------------------------------------------------------------------

    func tilt(_ on: Bool) {
        if on {
            guard motion.isDeviceMotionAvailable, !motion.isDeviceMotionActive else { return }
            motion.deviceMotionUpdateInterval = 1.0 / 60.0
            var smooth: Float = 0
            motion.startDeviceMotionUpdates(to: .main) { [weak self] m, _ in
                guard let self, let g = m?.gravity else { return }
                // held across (landscape either way round): gravity lies along the device's
                // x axis, and turning it like a wheel moves it into y (as on Android)
                let (ax, ay) = (Float(g.x), Float(g.y))
                let angle = atan2(ay * (ax < 0 ? -1 : 1), abs(ax)) * 180 / .pi
                let dead: Float = 2.5
                let a = abs(angle) < dead ? 0 : angle - dead * (angle < 0 ? -1 : 1)
                let turn = max(-1, min(1, a / 45))
                smooth += (turn - smooth) * 0.35
                self.tiltValue = smooth
                self.tiltSeen = true
            }
        } else {
            motion.stopDeviceMotionUpdates()
            tiltSeen = false
        }
    }

    func tiltValue(_ out: UnsafeMutablePointer<Float>) -> Bool {
        guard tiltSeen else { return false }
        out.pointee = tiltValue
        return true
    }
}

// --- the functions the game calls (C names, see apple.rs) ------------------------------------

@_cdecl("openomsi_swift_attach_window")
func openomsiSwiftAttachWindow(_ view: UnsafeMutableRawPointer) {
    let v = Unmanaged<UIView>.fromOpaque(view).takeUnretainedValue()
    MainActor.assumeIsolated { GameHost.shared.attach(v) }
}

@_cdecl("openomsi_swift_detach_window")
func openomsiSwiftDetachWindow(_ view: UnsafeMutableRawPointer) {
    let v = Unmanaged<UIView>.fromOpaque(view).takeUnretainedValue()
    MainActor.assumeIsolated { GameHost.shared.detach(v) }
}

@_cdecl("openomsi_swift_game_started")
func openomsiSwiftGameStarted() {
    MainActor.assumeIsolated { GameHost.shared.store.starting = false }
}

@_cdecl("openomsi_swift_show_launcher")
func openomsiSwiftShowLauncher() {
    MainActor.assumeIsolated { GameHost.shared.showLauncher() }
}

@_cdecl("openomsi_swift_tilt")
func openomsiSwiftTilt(_ on: Int32) {
    DispatchQueue.main.async { GameHost.shared.tilt(on != 0) }
}

@_cdecl("openomsi_swift_tilt_value")
func openomsiSwiftTiltValue(_ out: UnsafeMutablePointer<Float>) -> Int32 {
    // (asked from the game's frame, on the main thread)
    MainActor.assumeIsolated { GameHost.shared.tiltValue(out) ? 1 : 0 }
}

@_cdecl("openomsi_swift_haptic")
func openomsiSwiftHaptic(_ ms: UInt32) {
    DispatchQueue.main.async {
        UIImpactFeedbackGenerator(style: ms > 30 ? .medium : .light).impactOccurred()
    }
}

@_cdecl("openomsi_swift_open_url")
func openomsiSwiftOpenUrl(_ url: UnsafePointer<CChar>) {
    let s = String(cString: url)
    DispatchQueue.main.async { Platform.openURL(s) }
}

@_cdecl("openomsi_swift_safe_insets")
func openomsiSwiftSafeInsets(_ out: UnsafeMutablePointer<Float>) {
    MainActor.assumeIsolated {
        guard let w = GameHost.shared.gameWindow else { return }
        let s = Float(w.screen.scale)
        let i = w.safeAreaInsets
        // (the home bar is hidden while driving: only the sides, where the island and the
        // corners are)
        out[0] = Float(i.left) * s
        out[1] = 0
        out[2] = Float(i.right) * s
        out[3] = 0
    }
}

@_cdecl("openomsi_swift_frame_rate")
func openomsiSwiftFrameRate(_ fps: Int32, _ short: Int32) {
    DispatchQueue.main.async { GameHost.shared.frameRate(Int(fps), short: short != 0) }
}

@_cdecl("openomsi_swift_beat")
func openomsiSwiftBeat(_ out: UnsafeMutablePointer<Double>) -> Int32 {
    GameHost.Beat.lock.lock()
    defer { GameHost.Beat.lock.unlock() }
    out[0] = GameHost.Beat.at
    out[1] = GameHost.Beat.period
    out[2] = CACurrentMediaTime()
    return GameHost.Beat.period > 0 ? 1 : 0
}

@_cdecl("openomsi_swift_set_clipboard")
func openomsiSwiftSetClipboard(_ text: UnsafePointer<CChar>) -> Int32 {
    UIPasteboard.general.string = String(cString: text)
    return 1
}

// --- what the launcher asks of the system -------------------------------------------------------

enum Platform {
    static let isPhone = true

    @MainActor
    static var screenPixels: (width: Int, height: Int, refresh: Int) {
        let s = UIScreen.main
        return (Int(s.nativeBounds.width), Int(s.nativeBounds.height), s.maximumFramesPerSecond)
    }

    /// The Files app at the folder (the app's own folders show as "openOMSI" there).
    static func reveal(_ path: String) {
        var c = URLComponents(url: URL(fileURLWithPath: path), resolvingAgainstBaseURL: false)
        c?.scheme = "shareddocuments"
        if let u = c?.url { UIApplication.shared.open(u) }
    }

    static func openURL(_ s: String) {
        if let u = URL(string: s) { UIApplication.shared.open(u) }
    }

    @MainActor
    static func updateLauncherOrientation(turn: Bool) {
        guard UIDevice.current.userInterfaceIdiom == .phone, let host = GameHost.shared.launcherWindow?.rootViewController else { return }
        host.setNeedsUpdateOfSupportedInterfaceOrientations()
        if turn { GameHost.shared.scene?.requestGeometryUpdate(.iOS(interfaceOrientations: host.supportedInterfaceOrientations)) }
    }

    /// A folder or an archive chosen in the system's document picker.
    @MainActor
    static func pick(folder: Bool, types: [String] = [], completion: @escaping (URL?) -> Void) {
        let utis: [UTType] = folder ? [.folder] : (types.isEmpty ? [.item] : types.compactMap { UTType(filenameExtension: $0) })
        let picker = UIDocumentPickerViewController(forOpeningContentTypes: utis, asCopy: false)
        picker.allowsMultipleSelection = false
        let delegate = PickerDelegate(completion: completion)
        picker.delegate = delegate
        objc_setAssociatedObject(picker, &PickerDelegate.key, delegate, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
        var top = GameHost.shared.launcherWindow?.rootViewController
        while let p = top?.presentedViewController { top = p }
        top?.present(picker, animated: true)
    }

    /// A mod chosen in the picker: read where it lies, through the access the picker gave.
    static func importForInstall(_ url: URL) -> String {
        _ = url.startAccessingSecurityScopedResource()
        return url.path
    }

    /// The OMSI 2 folder chosen in the picker (iCloud Drive, a USB drive, another app's
    /// folder): the access is kept for the next starts as a bookmark.
    static func keepAccess(_ url: URL) -> String {
        _ = url.startAccessingSecurityScopedResource()
        if let b = try? url.bookmarkData(options: [], includingResourceValuesForKeys: nil, relativeTo: nil) {
            UserDefaults.standard.set(b, forKey: "rootBookmark")
        }
        return url.path
    }

    static func restoreAccess() {
        guard let b = UserDefaults.standard.data(forKey: "rootBookmark") else { return }
        var stale = false
        if let url = try? URL(resolvingBookmarkData: b, options: [], relativeTo: nil, bookmarkDataIsStale: &stale) {
            _ = url.startAccessingSecurityScopedResource()
            if stale { _ = keepAccess(url) }
        }
    }
}

final class PickerDelegate: NSObject, UIDocumentPickerDelegate {
    nonisolated(unsafe) static var key = 0
    let completion: (URL?) -> Void
    init(completion: @escaping (URL?) -> Void) { self.completion = completion }

    func documentPicker(_ controller: UIDocumentPickerViewController, didPickDocumentsAt urls: [URL]) {
        completion(urls.first)
    }

    func documentPickerWasCancelled(_ controller: UIDocumentPickerViewController) {
        completion(nil)
    }
}

import SwiftUI

/// The launcher with a gamepad (iPhone and iPad): the D-pad or the left stick moves a ring from
/// control to control, A presses, B goes back, LB and RB change the page, Start begins the drive.
/// Without a pad the marks below are not even made.
struct PadActions {
    var press: (() -> Void)?
    var adjust: ((_ sign: Double, _ held: Bool) -> Void)?
    var back: (() -> Void)?
    var start: (() -> Void)?
    var tabs: ((Int) -> Void)?
    /// The one to begin with when its list opens (the present choice).
    var first = false
    /// The card around it cuts off what stands out: the ring is drawn within the control.
    var inside = false
}

extension EnvironmentValues {
    /// What lies over the page: only the controls of the highest layer take the pad.
    @Entry var padLevel = 0
}

extension View {
    func padTarget(_ does: PadActions) -> some View {
        #if os(iOS)
        modifier(PadTarget(does: does))
        #else
        self
        #endif
    }

    /// A layer over the page (a sheet, a dialog) and what B does there.
    func padLayer(_ level: Int, back: (() -> Void)? = nil) -> some View {
        padTarget(PadActions(back: back)).environment(\.padLevel, level)
    }

    /// The system's sheet: B closes it.
    func padSheet() -> some View { modifier(PadSheet()) }

    /// A confirmation: the system's own cannot be answered with a pad.
    func confirm<A: View, M: View>(_ title: LocalizedStringKey, isPresented: Binding<Bool>, @ViewBuilder actions: @escaping () -> A, @ViewBuilder message: @escaping () -> M) -> some View {
        confirm(title, item: Binding(get: { isPresented.wrappedValue ? true : nil }, set: { isPresented.wrappedValue = $0 != nil }), actions: { _ in actions() }, message: { _ in message() })
    }

    func confirm<T, A: View, M: View>(_ title: LocalizedStringKey, item: Binding<T?>, @ViewBuilder actions: @escaping (T) -> A, @ViewBuilder message: @escaping (T) -> M) -> some View {
        modifier(Confirm(title: title, item: item, actions: actions, message: message))
    }
}

private struct Confirm<T, A: View, M: View>: ViewModifier {
    var title: LocalizedStringKey
    @Binding var item: T?
    var actions: (T) -> A
    var message: (T) -> M
    /// Kept while the question closes: `item` is empty by then.
    @State private var asked: T?
    @State private var open = false
    @State private var byPad = false

    func body(content: Content) -> some View {
        // (read here, so that the closures below are made again with it)
        let asked = asked
        return content
            .onChange(of: item != nil) { _, now in
                if let item {
                    self.asked = item
                    #if os(iOS)
                    byPad = PadFocus.shared.inUse
                    #endif
                }
                open = now
            }
            .confirmationDialog(title, isPresented: shown(false)) { if let asked { actions(asked) } } message: { if let asked { message(asked) } }
            #if os(iOS)
            .sheet(isPresented: shown(true)) {
                if let asked { PadConfirm(title: title, actions: { actions(asked) }, message: { message(asked) }) }
            }
            #endif
    }

    private func shown(_ pad: Bool) -> Binding<Bool> {
        Binding(get: { open && byPad == pad }, set: { if !$0 { open = false; item = nil } })
    }
}

struct PadSheet: ViewModifier {
    @Environment(\.dismiss) private var dismiss
    func body(content: Content) -> some View { content.padLayer(0) { dismiss() } }
}

#if os(iOS)
import GameController
import UIKit.UIGestureRecognizerSubclass

/// A button the pad can press, looking as `Look` says.
struct PadStyle<Look: ButtonStyle>: PrimitiveButtonStyle {
    var look: Look
    var inside = false
    func makeBody(configuration: Configuration) -> some View {
        Button(configuration).buttonStyle(look).padTarget(PadActions(press: configuration.trigger, inside: inside))
    }
}

struct PadPlainStyle: PrimitiveButtonStyle {
    var first = false
    func makeBody(configuration: Configuration) -> some View {
        Button(configuration).buttonStyle(.plain).padTarget(PadActions(press: configuration.trigger, first: first))
    }
}

extension PrimitiveButtonStyle where Self == PadPlainStyle {
    static var padPlain: PadPlainStyle { PadPlainStyle() }
    static func padPlain(first: Bool) -> PadPlainStyle { PadPlainStyle(first: first) }
}

private struct PadTarget: ViewModifier {
    var does: PadActions
    func body(content: Content) -> some View {
        content.overlay {
            if PadFocus.shared.connected { PadMark(does: does).allowsHitTesting(false).accessibilityHidden(true) }
        }
    }
}

private struct PadMark: UIViewRepresentable {
    var does: PadActions
    func makeUIView(context: Context) -> PadMarkView { PadMarkView() }
    func updateUIView(_ v: PadMarkView, context: Context) {
        v.does = does
        v.level = context.environment.padLevel
        v.enabled = context.environment.isEnabled
    }
}

final class PadMarkView: UIView {
    var does = PadActions()
    var level = 0
    var enabled = true
    var takes: Bool { enabled && (does.press != nil || does.adjust != nil) }
    var frameInWindow: CGRect { convert(bounds, to: nil) }
    var middle: CGPoint { convert(CGPoint(x: bounds.midX, y: bounds.midY), to: nil) }

    private let line = CALayer()
    var ring = false {
        didSet {
            if ring { layer.addSublayer(line) } else { line.removeFromSuperlayer() }
            setNeedsLayout()
        }
    }

    override func layoutSubviews() {
        super.layoutSubviews()
        guard ring else { return }
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        line.frame = bounds.insetBy(dx: does.inside ? 0 : -5, dy: does.inside ? 0 : -5)
        line.borderWidth = 3
        // (white: the amber would not show on an amber button)
        line.borderColor = UIColor(Theme.text).cgColor
        line.cornerRadius = min(12, line.frame.height / 2)
        CATransaction.commit()
    }

    var scroll: UIScrollView? {
        var v = superview
        while let s = v {
            if let s = s as? UIScrollView { return s }
            v = s.superview
        }
        return nil
    }

    var onScreen: Bool {
        let r = frameInWindow
        guard let window, window.bounds.intersects(r) else { return false }
        guard let s = scroll else { return true }
        return s.convert(s.bounds, to: nil).intersects(r)
    }
}

private final class TouchWatch: UIGestureRecognizer {
    override func touchesBegan(_ touches: Set<UITouch>, with event: UIEvent) {
        PadFocus.shared.touched()
        state = .failed
    }
}

@MainActor @Observable
final class PadFocus {
    static let shared = PadFocus()

    private(set) var connected = false
    /// The ring shows: the player works with the pad, not with a finger.
    private(set) var inUse = false

    private enum Key { case up, down, left, right, a, b, lb, rb, menu }

    @ObservationIgnored private weak var focus: PadMarkView?
    @ObservationIgnored private var held: [ObjectIdentifier: Set<Key>] = [:]
    @ObservationIgnored private var again: Timer?
    @ObservationIgnored private var awake: Timer?
    /// Where the ring was on each layer, for coming back to it.
    @ObservationIgnored private var places: [CGPoint] = []
    @ObservationIgnored private var active = false

    func start() {
        for n in [Notification.Name.GCControllerDidConnect, .GCControllerDidDisconnect] {
            NotificationCenter.default.addObserver(forName: n, object: nil, queue: .main) { n in
                let gone = n.name == .GCControllerDidDisconnect ? n.object as? GCController : nil
                MainActor.assumeIsolated { PadFocus.shared.listen(gone: gone) }
            }
        }
        let touch = TouchWatch()
        touch.cancelsTouchesInView = false
        GameHost.shared.launcherWindow?.addGestureRecognizer(touch)
        listen(true)
    }

    func touched() {
        guard inUse else { return }
        inUse = false
        focus?.ring = false
    }

    /// (`on`: the launcher is on the screen; the game reads the pads itself.
    /// `gone`: the pad just switched off, which the system's list can still hold)
    func listen(_ on: Bool? = nil, gone: GCController? = nil) {
        if let on { active = on }
        let pads = GCController.controllers().filter { $0 !== gone }.compactMap(\.extendedGamepad)
        connected = !pads.isEmpty
        if !connected { inUse = false; focus = nil }
        again?.invalidate()
        held = [:]
        for p in pads {
            // (a button still down from the drive is not a press here)
            held[ObjectIdentifier(p)] = active ? keys(p, []) : nil
            // (the profile's own handler: the game keeps those of the single buttons)
            p.valueChangedHandler = active ? { p, _ in MainActor.assumeIsolated { PadFocus.shared.changed(p) } } : nil
        }
    }

    private func keys(_ p: GCExtendedGamepad, _ before: Set<Key>) -> Set<Key> {
        let (x, y) = (p.leftThumbstick.xAxis.value, p.leftThumbstick.yAxis.value)
        func far(_ v: Float, _ k: Key) -> Bool { v > (before.contains(k) ? 0.4 : 0.6) }
        let down: [(Key, Bool)] = [
            (.up, p.dpad.up.isPressed || far(y, .up)), (.down, p.dpad.down.isPressed || far(-y, .down)),
            (.left, p.dpad.left.isPressed || far(-x, .left)), (.right, p.dpad.right.isPressed || far(x, .right)),
            (.a, p.buttonA.isPressed), (.b, p.buttonB.isPressed), (.lb, p.leftShoulder.isPressed), (.rb, p.rightShoulder.isPressed),
            (.menu, p.buttonMenu.isPressed),
        ]
        return Set(down.filter(\.1).map(\.0))
    }

    private func changed(_ p: GCExtendedGamepad) {
        let id = ObjectIdentifier(p)
        let before = held[id] ?? []
        let now = keys(p, before)
        guard now != before else { return }
        held[id] = now
        again?.invalidate()
        for k in now.subtracting(before) {
            act(k, held: false)
            if [.up, .down, .left, .right].contains(k) { repeatKey(k, after: 0.4) }
        }
        // (a phone sleeps while only the pad is touched)
        UIApplication.shared.isIdleTimerDisabled = true
        awake?.invalidate()
        awake = Timer.scheduledTimer(withTimeInterval: 120, repeats: false) { _ in
            MainActor.assumeIsolated { if PadFocus.shared.active { UIApplication.shared.isIdleTimerDisabled = false } }
        }
    }

    private func repeatKey(_ k: Key, after: TimeInterval) {
        again = Timer.scheduledTimer(withTimeInterval: after, repeats: false) { _ in
            MainActor.assumeIsolated {
                PadFocus.shared.act(k, held: true)
                PadFocus.shared.repeatKey(k, after: 0.1)
            }
        }
    }

    // --- the marks on the screen ---------------------------------------------------------------

    private var top: (view: UIView, depth: Int)? {
        guard var c = GameHost.shared.launcherWindow?.rootViewController else { return nil }
        var depth = 0
        while let p = c.presentedViewController, !p.isBeingDismissed { c = p; depth += 1 }
        return (c.view, depth)
    }

    /// The marks of the highest layer, and how deep that layer lies.
    private func marks() -> (all: [PadMarkView], depth: Int) {
        guard let top else { return ([], 0) }
        var found: [PadMarkView] = []
        var open = [top.view]
        while let v = open.popLast() {
            if v.isHidden { continue }
            if let m = v as? PadMarkView { found.append(m) }
            open += v.subviews
        }
        let level = found.map(\.level).max() ?? 0
        return (found.filter { $0.level == level }, top.depth * 10 + level)
    }

    private func act(_ k: Key, held: Bool) {
        let (all, depth) = marks()
        switch k {
        case .b: all.last { $0.does.back != nil }?.does.back?()
        case .menu: all.first { $0.does.start != nil && $0.enabled }?.does.start?()
        case .lb: all.first { $0.does.tabs != nil }?.does.tabs?(-1); places = []
        case .rb: all.first { $0.does.tabs != nil }?.does.tabs?(1); places = []
        case .a, .up, .down, .left, .right:
            guard let f = focus, f.ring, f.takes, all.contains(f) else { return settle() }
            if places.indices.contains(depth) { places[depth] = f.middle }
            switch k {
            case .a: f.does.press?()
            case .left where f.does.adjust != nil: f.does.adjust?(-1, held)
            case .right where f.does.adjust != nil: f.does.adjust?(1, held)
            default: return move(k, from: f, all)
            }
        }
        inUse = true
        // (once the page or the sheet has changed)
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.35) { self.settle() }
    }

    private func settle() {
        let (all, depth) = marks()
        guard active, connected else { return }
        if let f = focus, f.ring, f.takes, all.contains(f), f.onScreen { return }
        while places.count > depth + 1 { places.removeLast() }
        let opened = places.count <= depth
        let size = top?.view.bounds.size ?? .zero
        while places.count <= depth { places.append(CGPoint(x: size.width / 2, y: size.height * 0.3)) }
        let at = places[depth]
        func far(_ m: PadMarkView) -> CGFloat {
            let r = m.frameInWindow
            return hypot(max(r.minX - at.x, 0, at.x - r.maxX), max(r.minY - at.y, 0, at.y - r.maxY))
        }
        let near = all.filter { $0.takes && $0.onScreen }.min { far($0) < far($1) }
        if let m = (opened ? all.first { $0.does.first && $0.takes } : nil) ?? near { show(m, depth) }
    }

    private func show(_ m: PadMarkView, _ depth: Int) {
        focus?.ring = false
        focus = m
        m.ring = true
        inUse = true
        if let s = m.scroll { s.scrollRectToVisible(m.convert(m.bounds, to: s).insetBy(dx: -24, dy: -70), animated: true) }
        while places.count <= depth { places.append(.zero) }
        places[depth] = m.middle
    }

    private func move(_ k: Key, from f: PadMarkView, _ all: [PadMarkView], retried: Bool = false) {
        let depth = marks().depth
        let others = all.filter { $0.takes && $0 !== f }
        let s = f.scroll
        if k == .up || k == .down, let s {
            if let m = nearest(k, f, others.filter { $0.scroll === s }) { return show(m, depth) }
            // (a long list makes its rows as they come into view)
            let end = k == .down ? s.contentSize.height - s.bounds.height + s.adjustedContentInset.bottom : -s.adjustedContentInset.top
            let y = k == .down ? min(end, s.contentOffset.y + s.bounds.height * 0.6) : max(end, s.contentOffset.y - s.bounds.height * 0.6)
            if !retried, abs(y - s.contentOffset.y) > 1, (y > s.contentOffset.y) == (k == .down) {
                s.setContentOffset(CGPoint(x: s.contentOffset.x, y: y), animated: false)
                DispatchQueue.main.asyncAfter(deadline: .now() + 0.05) {
                    if f.window != nil { self.move(k, from: f, self.marks().all, retried: true) } else { self.settle() }
                }
                return
            }
        }
        if let m = nearest(k, f, others.filter { $0.onScreen }) { show(m, depth) }
    }

    /// The control next to `f` that way: the gap to it, a sideways offset counting three times.
    private func nearest(_ k: Key, _ f: PadMarkView, _ others: [PadMarkView]) -> PadMarkView? {
        // (turned so that every direction is "down")
        func turned(_ r: CGRect) -> CGRect {
            switch k {
            case .up: CGRect(x: r.minX, y: -r.maxY, width: r.width, height: r.height)
            case .left: CGRect(x: r.minY, y: -r.maxX, width: r.height, height: r.width)
            case .right: CGRect(x: r.minY, y: r.minX, width: r.height, height: r.width)
            default: r
            }
        }
        let a = turned(f.frameInWindow)
        // (sideways only to what stands beside it, not to a narrower control some rows away)
        let from = k == .up || k == .down ? a.midY : a.maxY - 4
        func score(_ m: PadMarkView) -> CGFloat? {
            let b = turned(m.frameInWindow)
            guard b.midY > a.midY + 1, b.minY >= from else { return nil }
            let aside = max(0, b.minX - a.maxX, a.minX - b.maxX)
            return max(0, b.minY - a.maxY) + 3 * aside + abs(b.midX - a.midX) * 0.05
        }
        return others.compactMap { m in score(m).map { (m, $0) } }.min { $0.1 < $1.1 }?.0
    }

    // --- lists and questions -------------------------------------------------------------------

    /// The options of a menu as a list of their own: the system's menu cannot be opened by a pad.
    func choose(_ options: [(value: String, label: String)], _ selection: String, _ onChange: @escaping (String) -> Void) {
        guard var c = GameHost.shared.launcherWindow?.rootViewController else { return }
        while let p = c.presentedViewController { c = p }
        let close = { [weak c] in c?.dismiss(animated: true); return }
        let list = PadChoices(options: options, selection: selection, close: close) { onChange($0); close() }
        let host = UIHostingController(rootView: list)
        host.overrideUserInterfaceStyle = .dark
        host.modalPresentationStyle = .formSheet
        c.present(host, animated: true)
    }
}

private struct PadChoices: View {
    var options: [(value: String, label: String)]
    var selection: String
    var close: () -> Void
    var onChange: (String) -> Void

    var body: some View {
        ScrollView {
            VStack(spacing: 6) {
                ForEach(options, id: \.value) { o in
                    let on = o.value == selection
                    Button { onChange(o.value) } label: {
                        HStack {
                            Text(o.label).font(.inter(15, .medium)).foregroundStyle(Theme.text)
                            Spacer()
                            if on { Image(systemName: "checkmark").font(.system(size: 14, weight: .bold)).foregroundStyle(Theme.accent) }
                        }
                        .padding(.horizontal, 14)
                        .frame(maxWidth: .infinity, minHeight: 46)
                        .surface(on ? Theme.accentSoft : Theme.surface2)
                        .contentShape(Rectangle())
                    }
                    .buttonStyle(.padPlain(first: on))
                }
            }
            .padding(16)
        }
        .background(Theme.surface.ignoresSafeArea())
        .padLayer(0, back: close)
    }
}

private struct PadConfirm<A: View, M: View>: View {
    @Environment(\.dismiss) private var dismiss
    var title: LocalizedStringKey
    var actions: () -> A
    var message: () -> M

    private struct Answer: PrimitiveButtonStyle {
        var done: () -> Void
        func makeBody(configuration: Configuration) -> some View {
            Button(role: configuration.role) { configuration.trigger(); done() } label: { configuration.label }
                .buttonStyle(.launcher(configuration.role == .destructive ? .danger : .plain, wide: true))
        }
    }

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 14) {
                Text(title).font(.inter(17, .semibold))
                message().font(.inter(14)).foregroundStyle(Theme.text2)
                actions().buttonStyle(Answer { dismiss() })
                Button("Cancel", role: .cancel) {}.buttonStyle(Answer { dismiss() })
            }
            .padding(20)
        }
        .foregroundStyle(Theme.text)
        .background(Theme.surface.ignoresSafeArea())
        .preferredColorScheme(.dark)
        .padSheet()
    }
}
#else
extension PrimitiveButtonStyle where Self == PlainButtonStyle {
    static var padPlain: PlainButtonStyle { .plain }
    static func padPlain(first: Bool) -> PlainButtonStyle { .plain }
}
#endif

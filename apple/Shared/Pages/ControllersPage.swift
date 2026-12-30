import SwiftUI

@MainActor
private func axisName(_ k: Int) -> String {
    let names = GameActions.script.read("AXES").list
    return k < names.count ? tr(names[k].string ?? "") : "\(k)"
}

private func buttonName(_ n: Int) -> String {
    guard n >= Pads.hats else { return tr("Button {n}", ["n": "\(n + 1)"]) }
    let h = n - Pads.hats
    return tr(["Hat {n} up", "Hat {n} right", "Hat {n} down", "Hat {n} left"][h % 4], ["n": "\(h / 4 + 1)"])
}

private func percent(_ v: Double) -> String { "\(Int((v * 100).rounded())) %" }

/// Controls → Game controllers (`launcher/ui/js/pages/controllers.js`): the devices, saved and connected, and what each does.
struct ControllersPage: View {
    @Environment(LauncherStore.self) private var store
    @State private var pads = Pads.shared
    @State private var chosen = ""
    @State private var wizard: Target?
    @State private var removing: PadDevice?
    @State private var capture: Capture?

    struct Target: Identifiable { var name: String; var guid: String?; var id: String { Pads.key(name, guid) } }
    struct Capture: Equatable { var device: String; var action: String }

    var body: some View {
        let entries = pads.entries
        let entry = entries.first { $0.id == chosen } ?? entries.first
        Group {
            if !pads.error.isEmpty {
                VStack(alignment: .leading, spacing: 10) {
                    Notice(text: pads.error, kind: .danger)
                    Button { Task { await pads.load() } } label: { Label("Try again", systemImage: "arrow.clockwise") }.buttonStyle(.secondary)
                }
            } else if !pads.loaded {
                ProgressView().controlSize(.small)
            } else {
                VStack(alignment: .leading, spacing: 16) {
                    list(entries, entry)
                    if let entry { detail(entry).id(entry.id) }
                }
            }
        }
        .task {
            if let shown = store.padShown { (chosen, store.padShown) = (shown, nil) }
            pads.off = off
            await pads.run(store)
        }
        .onChange(of: off) { _, o in pads.off = o }
        .onChange(of: pads.press) { _, p in if let p { pressed(p) } }
        .sheet(item: $wizard) { t in
            SetupWizard(target: t).launcherSheet(store)
        }
        .confirm("Remove this device", item: $removing) { d in
            Button("Remove", role: .destructive) {
                pads.remove(d)
                if pads.live(d.name, d.guid) == nil { setOn(d.name, true) }
            }
        } message: { _ in
            Text("Its axes and buttons are forgotten. While it is connected it can be set up again.")
        }
    }

    private var off: [String] { (store.setting("ctrl_off")?.string ?? "").split(separator: "|").map(String.init) }

    private func setOn(_ name: String, _ on: Bool) {
        let rest = off.filter { GameActions.script.call("namesMatch", $0, name).bool != true }
        store.set("ctrl_off", (on ? rest : rest + [name]).joined(separator: "|"))
    }

    private func pressed(_ p: Pads.Press) {
        if let c = capture, let d = pads.devices.first(where: { $0.id == c.device }) {
            guard pads.isFor(p, d.name, d.guid) else { return }
            capture = nil
            pads.change(d, "assignButton", p.button, c.action)
        } else if wizard == nil, let e = pads.entries.first(where: { pads.isFor(p, $0.name, $0.guid ?? $0.live?.guid) }), e.id != chosen {
            chosen = e.id
        }
    }

    private func list(_ entries: [Pads.Entry], _ entry: Pads.Entry?) -> some View {
        Card("Devices", actions: pads.saving ? AnyView(ProgressView().controlSize(.small)) : nil) {
            if entries.isEmpty {
                EmptyState(icon: "gamecontroller", text: "No game controller is connected, and none is set up. Connect a wheel, pedals or a joystick; a gamepad works without setting up (left stick steers, the triggers are the pedals).")
            }
            LazyVGrid(columns: [GridItem(.adaptive(minimum: 260), spacing: 8)], spacing: 8) {
                ForEach(entries) { e in
                    ListItem(title: e.name, subtitle: state(e), icon: e.kind == .pad ? "gamecontroller.fill" : e.kind == .buttons ? "keyboard" : "steeringwheel", selected: e.id == entry?.id) {
                        capture = nil
                        chosen = e.id
                    }
                }
            }
            if !pads.fileError.isEmpty { Notice(text: pads.fileError, kind: .warn) }
        }
    }

    private func state(_ e: Pads.Entry) -> String {
        if off.contains(where: { GameActions.script.call("namesMatch", $0, e.name).bool == true }) { return String(localized: "Switched off") }
        if e.saved != nil { return e.live == nil ? String(localized: "Not connected") : String(localized: "Connected") }
        return e.kind == .pad ? String(localized: "Ready to play") : String(localized: "Not set up yet")
    }

    @ViewBuilder
    private func detail(_ e: Pads.Entry) -> some View {
        let used = Binding(get: { !pads.isOff(e.name) }, set: { setOn(e.name, $0) })
        if let d = e.saved {
            Card {
                head(e, used: used) {
                    Button { removing = d } label: { Image(systemName: "trash") }.buttonStyle(.launcher(.ghost, small: true)).help("Remove this device").accessibilityLabel(Text("Remove this device"))
                }
                if e.live == nil { Notice(text: String(localized: "Not connected: plug it in to see it answer. What it does is kept.")) }
                if d.given.contains(where: { g in Keys.hGears.contains { $0.caseInsensitiveCompare(g.action) == .orderedSame } }), !store.flag("momentary_gears") {
                    Notice(text: String(localized: "H-pattern gears are assigned. If your shifter has no neutral button, turn on return to neutral:"), kind: .warn)
                    SettingRows("momentary_gears")
                }
            }
            if e.kind == .pad { GamepadCard(entry: e) }
            if e.kind != .buttons { AxesCard(device: d, live: e.live, pad: e.kind == .pad) { wizard = Target(name: d.name, guid: d.guid) } }
            if e.kind == .wheel, d.steers || d.feedback || e.live?.ff == true { WheelCards(device: d, live: e.live) }
            ButtonsCard(device: d, live: e.live, capture: $capture)
        } else if let live = e.live, live.gamepad {
            Card {
                head(e, used: used) {
                    Button { chosen = pads.add(e.name, live.guid).id } label: { Label("Change its buttons", systemImage: "slider.horizontal.3") }.buttonStyle(.secondary)
                }
                Text("Ready to play: the left stick steers, the right trigger accelerates and the left one brakes.").font(.inter(13)).foregroundStyle(Theme.muted)
                LiveAxes(live: live)
            }
            GamepadCard(entry: e)
        } else if let live = e.live {
            let buttonsOnly = live.buttons_only == true || live.axes.isEmpty
            Card {
                head(e, used: used) { EmptyView() }
                Text(buttonsOnly ? "Not set up yet: give its buttons what they do." : "Not set up yet: the assistant finds the wheel and the pedals in a few steps. Until then its X axis steers.")
                    .font(.inter(13)).foregroundStyle(Theme.muted).fixedSize(horizontal: false, vertical: true)
                LiveAxes(live: live)
                HStack(spacing: 8) {
                    if !buttonsOnly { Button { wizard = Target(name: live.name, guid: live.guid) } label: { Label("Set up step by step", systemImage: "play.fill") }.buttonStyle(.primary) }
                    Button { chosen = pads.add(live.name, live.guid).id } label: { Label("Set up its buttons only", systemImage: "plus") }.buttonStyle(.secondary)
                }
            }
        }
    }

    private func head<A: View>(_ e: Pads.Entry, used: Binding<Bool>, @ViewBuilder _ actions: () -> A) -> some View {
        VStack(alignment: .leading, spacing: 10) {
            HStack(spacing: 10) {
                Text(verbatim: e.name).font(.inter(17, .semibold)).fixedSize(horizontal: false, vertical: true)
                Tag(text: state(e), kind: e.live != nil && used.wrappedValue ? .ok : .plain)
                Spacer()
                actions()
            }
            ToggleRow(label: "Use this device", isOn: used.wrappedValue) { used.wrappedValue = $0 }
        }
    }
}

// --- what a device shows --------------------------------------------------------------------

private struct Meter: View {
    var value: Double
    var centre = true

    var body: some View {
        GeometryReader { g in
            let v = min(1, max(centre ? -1 : 0, value))
            let at = centre ? (v + 1) / 2 : v
            let from = centre ? min(0.5, at) : 0
            ZStack(alignment: .leading) {
                Capsule().fill(Theme.surface3)
                Capsule().fill(Theme.accent).frame(width: max(3, (centre ? abs(at - 0.5) : at) * g.size.width)).offset(x: from * g.size.width)
            }
        }
        .frame(height: 6)
        .accessibilityHidden(true)
    }
}

private struct LiveAxes: View {
    var live: Pads.Connected?

    var body: some View {
        ForEach(live?.axes ?? [], id: \.first) { a in
            HStack(spacing: 12) {
                Text(verbatim: axisName(Int(a[0]))).font(.inter(13)).foregroundStyle(Theme.text2).frame(width: 110, alignment: .leading)
                Meter(value: a.count > 1 ? a[1] : 0)
            }
        }
    }
}

private struct GamepadCard: View {
    @Environment(LauncherStore.self) private var store
    var entry: Pads.Entry

    var body: some View {
        let pads = Pads.shared
        let set = store.setting("pad_type")?.string ?? "auto"
        let kind = set == "auto" ? entry.live?.pad ?? "xbox" : set
        Card("Gamepad") {
            SettingRows("pad_type")
            if let d = entry.saved, entry.live?.ff == true {
                SliderField(label: "Vibration", value: d.forces[1], range: 0 ... 2, step: 0.05, format: percent) { pads.setForce(d, 1, $0) }
            }
            SettingRows("pad_buttons")
            if store.flag("pad_buttons", true), entry.saved?.given.isEmpty ?? true {
                LazyVGrid(columns: [GridItem(.adaptive(minimum: 250), spacing: 12, alignment: .leading)], alignment: .leading, spacing: 8) {
                    ForEach(pads.padButtons, id: \.action) { b in
                        let name = tr(kind == "ps4" ? b.ps4 : kind == "ps5" ? b.ps5 : b.xbox)
                        legend(name, b.action)
                        if let held = b.held { legend(tr("{button}, held down", ["button": name]), held) }
                    }
                }
            }
            SectionTitle("Sticks")
            SettingRows("pad_steer_speed", "pad_steer_smooth", "pad_deadzone", "pad_steer_linear")
        }
    }

    private func legend(_ button: String, _ action: String) -> some View {
        HStack(spacing: 8) {
            KeyChip(text: button)
            Text(verbatim: Keys.label(action)).font(.inter(13)).foregroundStyle(Theme.text2)
        }
    }
}

private struct KeyChip: View {
    var text: String
    var lit = false

    var body: some View {
        Text(verbatim: text).font(.inter(12, .semibold)).foregroundStyle(lit ? Theme.accentText : Theme.text)
            .padding(.horizontal, 7).frame(minHeight: 24)
            .background(lit ? Theme.accent : Theme.surface3, in: RoundedRectangle(cornerRadius: 4, style: .continuous))
    }
}

private struct AxesCard: View {
    @Environment(LauncherStore.self) private var store
    @Environment(\.compactLayout) private var compact
    var device: PadDevice
    var live: Pads.Connected?
    var pad: Bool
    var setUp: () -> Void

    var body: some View {
        let js = GameActions.script
        Card("Axes and pedals", hint: pad ? "With no axis given here, the left stick steers and the triggers are the pedals." : "Move a control: its line lights up.",
             actions: AnyView(Button { setUp() } label: { Label("Set up step by step", systemImage: "play.fill") }.buttonStyle(.launcher(.plain, small: true)).disabled(live == nil))) {
            if !pad, !device.steers { Notice(text: String(localized: "No axis steers yet."), kind: .warn) }
            ForEach(Array(device.axes.enumerated()), id: \.offset) { k, a in
                if live == nil || a.use >= 0 || live?.value(k) != nil { axis(k, a, js) }
            }
            if !pad {
                SectionTitle("Dead zone")
                SliderField(label: "Dead zone", value: store.setting("ctrl_deadzone")?.double ?? 0, range: 0 ... 0.3, step: 0.01, format: percent) { store.set("ctrl_deadzone", ($0 * 100).rounded() / 100) }
                zone("steer", "Steering dead zone")
                zone("throttle", "Throttle dead zone")
                zone("brake", "Brake dead zone")
                zone("clutch", "Clutch dead zone")
                zone("throttlebrake", "Combined pedals dead zone")
                SettingRows("pedal_throttle", "pedal_brake", "momentary_gears")
            }
        }
    }

    private func axis(_ k: Int, _ a: PadDevice.Axis, _ js: SharedScript) -> some View {
        let curve = js.read("CURVE").int ?? 0
        let raw = live?.value(k)
        let now = raw.flatMap { a.use >= 0 ? js.call("gameValue", $0, [a.use, a.reversed, a.flags]) : nil }
        let use = SelectField(options: pairs(js.read("FUNCS")), selection: "\(a.use)", onChange: { var n = a; n.use = Int($0) ?? -1; Pads.shared.setAxis(device, k, n) })
        let shape = SelectField(options: pairs(js.call("curves", [a.use, a.reversed, a.flags])), selection: "\(a.flags & curve)", onChange: { var n = a; n.flags = (a.flags & ~curve) | (Int($0) ?? 0); Pads.shared.setAxis(device, k, n) })
        return VStack(alignment: .leading, spacing: 8) {
            HStack(spacing: 12) {
                Text(verbatim: axisName(k)).font(.inter(14, .medium)).frame(width: 110, alignment: .leading)
                Meter(value: now?["x"]?.double ?? raw ?? 0, centre: now?["centre"]?.bool ?? true).opacity(raw == nil ? 0.3 : 1)
            }
            let layout = compact ? AnyLayout(VStackLayout(alignment: .leading, spacing: 8)) : AnyLayout(HStackLayout(spacing: 12))
            layout {
                use.frame(maxWidth: .infinity)
                if a.use >= 0 {
                    if a.use < 5 { shape.frame(maxWidth: .infinity).help("Response curve").accessibilityLabel(Text("Response curve")) }
                    Toggle(isOn: Binding(get: { a.reversed }, set: { var n = a; n.reversed = $0; Pads.shared.setAxis(device, k, n) })) { Text("Reversed").font(.inter(13)) }.toggleStyle(.launcher)
                }
            }
        }
        .padding(.vertical, 4)
    }

    private func pairs(_ list: JSON) -> [(value: String, label: String)] {
        list.list.map(\.list).filter { $0.count > 1 }.map { (value: "\($0[0].int ?? 0)", label: tr($0[1].string ?? "")) }
    }

    private func zone(_ axis: String, _ label: LocalizedStringKey) -> some View {
        let spec = store.setting("ctrl_deadzone_axes")?.string ?? ""
        return SliderField(label: label, value: GameActions.script.call("zoneOf", spec, axis).double ?? -0.01, range: -0.01 ... 0.3, step: 0.01, format: { $0 < -0.005 ? String(localized: "General") : percent($0) }, help: String(localized: "This axis's own dead zone; \"General\" follows the dead zone above")) { v in
            store.set("ctrl_deadzone_axes", GameActions.script.call("withZone", spec, axis, v < -0.005 ? NSNull() : v as Any).string ?? "")
        }
    }
}

private struct WheelCards: View {
    @Environment(LauncherStore.self) private var store
    var device: PadDevice
    var live: Pads.Connected?
    @State private var testing = false

    var body: some View {
        let feedback = live?.ff == true || device.feedback
        Card("Steering wheel", hint: "For every wheel") {
            SettingRows("wheel_range", "wheel_lock", "cab_wheel_rotation")
            if feedback { SettingRows("ff_enabled") }
        }
        if feedback {
            let tune = GameActions.script.call("tuneOf", device.raw.any)
            let axis = device.axes.firstIndex { $0.use == 0 }
            Card("Force feedback", actions: AnyView(Button("Reset tuning") { Pads.shared.set(device, "ff_tune", .null) }.buttonStyle(.launcher(.ghost, small: true)).disabled(!device.tuned))) {
                if !store.snapshot.instances.isEmpty { Notice(text: String(localized: "Changes take effect the next time you drive, or after Reload saved controllers in the game's controller menu."), kind: .warn) }
                if untested {
                    Notice(text: wheelDirectionText(device.name), kind: .warn)
                    HStack(spacing: 8) {
                        Button("Test the direction") { testing = true }.buttonStyle(.launcher(.primary, small: true)).disabled(axis == nil)
                        Button { Pads.shared.set(device, "ff_invert", .bool(inverted)) } label: { Label("The direction is right", systemImage: "checkmark") }.buttonStyle(.launcher(.plain, small: true))
                    }
                }
                SectionTitle("Steering")
                slider("Steering force", "Overall strength of the steering forces on this wheel; lower it on a strong direct-drive base, raise it on a weak wheel.", device.forces[0], 2) { Pads.shared.setForce(device, 0, $0) }
                tuned("centring", "Self-centring", "How strongly the moving bus turns the wheel back to straight after a turn; it never pulls while the bus is stopped.", tune, 2)
                tuned("damping", "Damping", "How much the wheel resists fast movement, so a released wheel settles at the centre instead of swinging past it; raise it if the wheel oscillates.", tune, 3)
                tuned("parking", "Parking resistance", "How heavy the wheel is to turn while the bus stands or crawls; it eases as the bus rolls.", tune, 2)
                SectionTitle("Fine tuning")
                tuned("min_force", "Minimum force", "Lifts the smallest forces above the point where your wheel starts to feel them; useful on belt and gear wheels with a dead centre, leave at 0 on direct drive.", tune, 0.3, step: 0.01)
                tuned("smoothing", "Smoothing", "Softens sudden steps in the steering force that can feel grainy on strong wheels at low frame rates; higher values add a little delay.", tune, 0.05, step: 0.001) { $0 < 0.0005 ? String(localized: "Off") : "\(Int(($0 * 1000).rounded())) ms" }
                SectionTitle("Vibration")
                slider("Vibration", "Overall strength of shakes, kerb jolts and the road and engine tremble on this wheel.", device.forces[1], 2) { Pads.shared.setForce(device, 1, $0) }
                SettingRows("ff_road_vib", "ff_impact_vib", "ff_engine_vib", "ff_fade")
                ToggleRow(label: "Invert force feedback", isOn: inverted) { Pads.shared.set(device, "ff_invert", .bool($0)) }
                Button { testing = true } label: { Label("Test the direction", systemImage: "play.fill") }.buttonStyle(.secondary).disabled(live == nil || axis == nil)
            }
            .sheet(isPresented: $testing) {
                VStack(alignment: .leading, spacing: 14) {
                    Text("Force feedback direction").font(.inter(17, .semibold))
                    FeedbackTest(name: live?.name ?? device.name, connected: live != nil, axis: axis ?? 0, inverted: inverted) { testing = false } done: {
                        Pads.shared.set(device, "ff_invert", .bool($0))
                        testing = false
                    }
                }
                .padding(24).frame(minWidth: 340, maxWidth: 560).background(Theme.surface.ignoresSafeArea()).launcherSheet(store)
            }
        }
    }

    private var untested: Bool {
        guard let live, !Pads.shared.isOff(device.name) else { return false }
        return GameActions.script.call("untestedWheel", device.raw.any, ["ff": live.ff, "gamepad": live.gamepad], ["ff_enabled": store.flag("ff_enabled", true)]).bool == true
    }
    private var inverted: Bool { device.raw["ff_invert"]?.bool ?? (store.flag("ff_invert") || live?.ff_inverted == true) }

    private func slider(_ label: LocalizedStringKey, _ help: String, _ value: Double, _ max: Double, step: Double = 0.05, format: @escaping (Double) -> String = percent, _ commit: @escaping (Double) -> Void) -> some View {
        SliderField(label: label, value: value, range: 0 ... max, step: step, format: format, help: tr(help), commit: commit)
    }

    private func tuned(_ key: String, _ label: LocalizedStringKey, _ help: String, _ tune: JSON, _ max: Double, step: Double = 0.05, format: @escaping (Double) -> String = percent) -> some View {
        slider(label, help, tune[key]?.double ?? 0, max, step: step, format: format) { Pads.shared.change(device, "setTune", [key: $0]) }
    }
}

func wheelDirectionText(_ name: String) -> String {
    tr("{name}: check once which way its force feedback pushes. The wrong way round, the wheel pulls away from the centre instead of returning to it.", ["name": name])
}

/// Two short pushes that find which way the wheel's force goes.
private struct FeedbackTest: View {
    var name: String
    var connected: Bool
    var axis: Int
    @State var inverted: Bool
    var cancel: () -> Void
    var done: (Bool) -> Void
    @State private var strength = 0.2
    @State private var token: UInt64 = 0
    @State private var result = ""
    @State private var failed = false

    init(name: String, connected: Bool, axis: Int, inverted: Bool, cancel: @escaping () -> Void, done: @escaping (Bool) -> Void) {
        self.name = name
        self.connected = connected
        self.axis = axis
        self._inverted = State(initialValue: inverted)
        self.cancel = cancel
        self.done = done
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            Notice(text: String(localized: "INJURY RISK: TAKE YOUR HANDS OFF THE WHEEL. Keep hands and fingers clear before starting and throughout the test."), kind: .danger)
            Text("The test applies two short forces in opposite directions.").font(.inter(13)).foregroundStyle(Theme.text2)
            if token != 0 { HStack(spacing: 8) { ProgressView().controlSize(.small); Text("Testing: keep your hands off the wheel...").foregroundStyle(Theme.muted) } }
            if !result.isEmpty { Notice(text: result, kind: failed ? .danger : .info) }
            SliderField(label: "Test strength", value: strength, range: 0.2 ... 0.5, step: 0.01, format: percent, help: String(localized: "If the wheel barely moves, increase Test strength and retry. Keep your hands clear.")) { strength = $0 }
            ToggleRow(label: "Invert force feedback", help: "If detection is inconclusive, retry or choose the direction manually. You can change it later on this device's page.", isOn: inverted) { inverted = $0 }
            HStack(spacing: 8) {
                Button("Cancel", action: cancel).buttonStyle(.ghost)
                Spacer()
                Button { Task { await start() } } label: { Label("Start test", systemImage: "play.fill") }.buttonStyle(.secondary).disabled(token != 0 || !connected)
                Button("Finish") { done(inverted) }.buttonStyle(.primary).disabled(token != 0)
            }
        }
        .onDisappear(perform: stop)
    }

    private func start() async {
        struct Reply: Decodable, Sendable { var invert: Bool }
        let mine = UInt64(Date().timeIntervalSince1970 * 1000)
        token = mine
        result = ""
        Pads.shared.paused = true
        let (name, axis, strength) = (name, axis, strength)
        do {
            let r = try await offMain { try Bridge.api(Reply.self, "controllers_ffb_test", ["name": name, "axis": axis, "strength": strength, "token": mine]) }
            inverted = r.invert
            failed = false
            result = String(localized: r.invert ? "Direction detected: inverted" : "Direction detected: normal")
        } catch {
            failed = true
            result = error.localizedDescription
        }
        Pads.shared.paused = false
        token = 0
    }

    private func stop() {
        guard token != 0 else { return }
        let mine = token
        Task.detached { _ = try? Bridge.api("controllers_ffb_stop", ["token": mine]) }
    }
}

private struct ButtonsCard: View {
    @Environment(LauncherStore.self) private var store
    var device: PadDevice
    var live: Pads.Connected?
    @Binding var capture: ControllersPage.Capture?
    @State private var view = "actions"
    @State private var query = ""
    @State private var lit: Int?
    @State private var hats: Set<Int> = []
    @State private var picking: Pick?
    @State private var keys = Keys.stockLists

    struct Pick: Identifiable { var button: Int; var old: String?; var id: String { "\(button)/\(old ?? "")" } }

    var body: some View {
        Card("Buttons", hint: "Press a button on the device: it lights up here.", actions: AnyView(Segmented(items: [("actions", "By action"), ("buttons", "By button")], selection: view) { view = $0 })) {
            if let c = capture, c.device == device.id {
                HStack(spacing: 12) {
                    VStack(alignment: .leading, spacing: 2) {
                        Text(verbatim: Keys.label(c.action)).font(.inter(14, .semibold))
                        Text("Press a button on the device...").font(.inter(12.5)).foregroundStyle(Theme.muted)
                    }
                    Spacer()
                    Button("Cancel") { capture = nil }.buttonStyle(.launcher(.plain, small: true))
                }
                .padding(12).background(Theme.accentSoft, in: RoundedRectangle(cornerRadius: 8, style: .continuous))
            } else if let lit {
                HStack(spacing: 8) {
                    KeyChip(text: buttonName(lit), lit: true)
                    Text(verbatim: device.actions(lit).isEmpty ? String(localized: "Nothing") : device.actions(lit).map { Keys.label($0) }.joined(separator: " + ")).font(.inter(13))
                }
            }
            if view == "actions" { byAction } else { byButton }
        }
        .onChange(of: Pads.shared.press) { _, p in
            guard let p, Pads.shared.isFor(p, device.name, device.guid ?? live?.guid) else { return }
            lit = p.button
            if p.button >= Pads.hats { hats.insert((p.button - Pads.hats) / 4) }
        }
        .task(id: lit) {
            try? await Task.sleep(for: .seconds(4))
            if !Task.isCancelled { lit = nil }
        }
        .task {
            if let k = try? Bridge.get(KeyLists.self, "cli", ["cmd": "keybindings", "arg": [String: Any]()]) { keys = k }
            await GameActions.shared.load(keys, scan: store.snapshot.instances.isEmpty)
        }
        .sheet(item: $picking) { p in
            ActionPicker(title: plainKey(buttonName(p.button)), bindings: keys, buttons: groups.flatMap(\.actions) + keys.vehicles.map(\.action)) { a in
                picking = nil
                var raw = device.raw
                if let old = p.old { raw = GameActions.script.call("unbindButton", raw.any, p.button, old) }
                Pads.shared.set(device, GameActions.script.call("assignButton", raw.any, p.button, a))
            }
            .launcherSheet(store)
        }
    }

    private var groups: [(title: String, actions: [String])] {
        GameActions.script.read("PAD_ACTION_GROUPS").list.map(\.list).filter { $0.count > 1 }.map { ($0[0].string ?? "", $0[1].list.compactMap(\.string)) }
    }

    @ViewBuilder
    private var byAction: some View {
        let given = device.given
        let grouped = Set(groups.flatMap(\.actions).map { $0.lowercased() })
        let others = given.map(\.action).filter { !grouped.contains($0.lowercased()) }
        let q = query.trimmingCharacters(in: .whitespaces)
        SearchField(prompt: "Search actions...", text: $query)
        if q.isEmpty {
            ForEach(groups, id: \.title) { g in
                SectionTitle(LocalizedStringKey(g.title))
                rows(g.actions, given)
            }
            if !others.isEmpty {
                SectionTitle("Other")
                rows(others, given)
            }
        } else {
            let all = groups.flatMap(\.actions) + others
            let known = Set(all.map { $0.lowercased() })
            let hits = (all + GameActions.shared.found.filter { !known.contains($0.lowercased()) }).filter { Keys.label($0).localizedCaseInsensitiveContains(q) || $0.localizedCaseInsensitiveContains(q) }
            if hits.isEmpty { EmptyState(icon: "magnifyingglass", title: "No matching actions.") }
            rows(Array(hits.prefix(100)), given)
            if hits.count > 100 { Text(tr("Showing the first {shown} of {n}: search to narrow the list.", ["shown": "100", "n": "\(hits.count)"])).font(.inter(12.5)).foregroundStyle(Theme.muted) }
        }
    }

    private func rows(_ actions: [String], _ given: [(action: String, buttons: [Int])]) -> some View {
        VStack(spacing: 0) {
            ForEach(actions, id: \.self) { a in
                let on = given.first { $0.action.caseInsensitiveCompare(a) == .orderedSame }?.buttons ?? []
                HStack(spacing: 8) {
                    Text(verbatim: Keys.label(a)).font(.inter(14)).foregroundStyle(on.isEmpty ? Theme.text2 : Theme.text).frame(maxWidth: .infinity, alignment: .leading)
                    ForEach(on, id: \.self) { n in
                        Button { Pads.shared.change(device, "unbindButton", n, a) } label: {
                            HStack(spacing: 5) {
                                KeyChip(text: buttonName(n), lit: n == lit)
                                Image(systemName: "xmark").font(.system(size: 10, weight: .bold)).foregroundStyle(Theme.muted)
                            }
                        }
                        .buttonStyle(.padPlain).help("Remove").accessibilityLabel(Text(verbatim: "\(tr("Remove")) \(buttonName(n))"))
                    }
                    Button { capture = .init(device: device.id, action: a) } label: {
                        if on.isEmpty { Text("Assign") } else { Image(systemName: "plus") }
                    }
                    .buttonStyle(.launcher(.ghost, small: true)).disabled(live == nil).accessibilityLabel(Text(verbatim: "\(tr("Assign")) \(Keys.label(a))"))
                }
                .padding(.vertical, 5)
                Divider().overlay(Theme.surface2)
            }
        }
    }

    @ViewBuilder
    private var byButton: some View {
        let last = (device.buttons.enumerated().filter { !$0.element.action.isEmpty && $0.offset < Pads.hats }.map(\.offset).max() ?? -1) + 1
        let count = min(Pads.hats, max(live?.buttons ?? 0, last, lit.map { $0 < Pads.hats ? $0 + 1 : 0 } ?? 0))
        let used = device.given.flatMap(\.buttons).filter { $0 >= Pads.hats }.map { ($0 - Pads.hats) / 4 }
        let shown = hats.union(used).sorted()
        if count == 0, shown.isEmpty { EmptyState(icon: "gamecontroller", text: "Press a button on the device: it lights up here.") }
        ForEach(0 ..< count, id: \.self) { button($0) }
        ForEach(shown, id: \.self) { h in
            HStack {
                Text(verbatim: tr("Hat {n}", ["n": "\(h + 1)"])).font(.inter(14, .semibold))
                Spacer()
                Button("Look around with it") { Pads.shared.change(device, "lookAround", h) }.buttonStyle(.launcher(.plain, small: true))
            }
            ForEach(0 ..< 4, id: \.self) { button(Pads.hats + h * 4 + $0) }
        }
    }

    private func button(_ n: Int) -> some View {
        let actions = device.actions(n)
        return VStack(alignment: .leading, spacing: 8) {
            HStack(alignment: .top, spacing: 12) {
                KeyChip(text: buttonName(n), lit: n == lit).frame(width: 110, alignment: .leading)
                VStack(alignment: .leading, spacing: 6) {
                    ForEach(actions, id: \.self) { a in
                        HStack(spacing: 6) {
                            Button(Keys.label(a)) { picking = Pick(button: n, old: a) }.buttonStyle(.launcher(.plain, small: true))
                            Button { Pads.shared.change(device, "unbindButton", n, a) } label: { Image(systemName: "xmark") }.buttonStyle(.launcher(.ghost, small: true)).help("Remove").accessibilityLabel(Text("Remove"))
                        }
                    }
                    if !actions.isEmpty {
                        HStack(spacing: 16) {
                            Toggle(isOn: Binding(get: { device.latching.contains(n) }, set: { Pads.shared.change(device, "setLatching", n, $0) })) { Text("Latching").font(.inter(12.5)) }
                            Toggle(isOn: Binding(get: { n < device.buttons.count && device.buttons[n].continuous }, set: { Pads.shared.change(device, "setContinuous", n, $0) })) { Text("Continuous").font(.inter(12.5)) }
                        }
                        .toggleStyle(.launcher).foregroundStyle(Theme.muted)
                    }
                }
                Spacer(minLength: 0)
                Button { picking = Pick(button: n) } label: { if actions.isEmpty { Text("Assign") } else { Image(systemName: "plus") } }
                    .buttonStyle(.launcher(.ghost, small: true)).help("Add another action").accessibilityLabel(Text("Add another action"))
            }
            Divider().overlay(Theme.surface2)
        }
    }
}

// --- the assistant ---------------------------------------------------------------------------

private struct SetupWizard: View {
    @Environment(LauncherStore.self) private var store
    @Environment(\.dismiss) private var dismiss
    var target: ControllersPage.Target
    @State private var step = 0
    @State private var rest: [Double?] = []
    @State private var at: [[Double?]?] = []
    @State private var error = ""

    private static let steps: [(title: LocalizedStringKey, text: LocalizedStringKey)] = [
        ("Let go of everything", "Take your hands off the wheel and your feet off the pedals (the wheel in the middle), then press Next."),
        ("Steering", "Turn the wheel (or move the stick) all the way to the LEFT and hold it there, then press Next."),
        ("Throttle", "Press the throttle pedal all the way down and hold it, then press Next. No pedals: Skip."),
        ("Brake", "Press the brake pedal all the way down and hold it, then press Next. No brake pedal: Skip."),
        ("Clutch", "Press the clutch pedal all the way down and hold it, then press Next. No clutch: Skip."),
    ]

    var body: some View {
        let live = Pads.shared.live(target.name, target.guid)
        VStack(alignment: .leading, spacing: 16) {
            HStack(spacing: 6) { ForEach(0 ... Self.steps.count, id: \.self) { i in Capsule().fill(i <= step ? Theme.accent : Theme.surface3).frame(height: 4) } }.accessibilityHidden(true)
            Text(verbatim: target.name).font(.inter(12.5)).foregroundStyle(Theme.muted)
            if step == Self.steps.count, let axis = steering {
                Text("Force feedback direction").font(.inter(18, .semibold))
                FeedbackTest(name: live?.name ?? target.name, connected: live != nil, axis: axis, inverted: Pads.shared.device(target.name, target.guid)?.raw["ff_invert"]?.bool ?? (store.flag("ff_invert") || live?.ff_inverted == true)) { finish(nil) } done: { finish($0) }
            } else {
                ask(live)
            }
        }
        .padding(24)
        .frame(minWidth: 340, idealWidth: 560, maxWidth: 620)
        .background(Theme.surface.ignoresSafeArea())
    }

    @ViewBuilder
    private func ask(_ live: Pads.Connected?) -> some View {
        let s = Self.steps[min(step, Self.steps.count - 1)]
        let now = snapshot(live)
        let found = step > 0 ? moved(now, except: taken) : nil
        Text(s.title).font(.inter(18, .semibold))
        Text(s.text).font(.inter(14)).foregroundStyle(Theme.text2).fixedSize(horizontal: false, vertical: true)
        if live == nil { Notice(text: String(localized: "The device is not connected: plug it in (the list on the left marks it green)."), kind: .danger) }
        LiveAxes(live: live)
        if let found { Label(tr("Found: {axis}", ["axis": axisName(found)]), systemImage: "checkmark").font(.inter(14)).foregroundStyle(Theme.ok) }
        if !error.isEmpty { Notice(text: tr(error), kind: .danger) }
        HStack(spacing: 8) {
            Button("Cancel") { dismiss() }.buttonStyle(.ghost)
            if step > 0 { Button("Back", action: back).buttonStyle(.ghost) }
            Spacer()
            if step > 0 { Button("Skip") { next(nil, live) }.buttonStyle(.secondary) }
            Button("Next") {
                if step == 0, live?.axes.isEmpty != false {
                    error = "The device shows no axis yet: move the wheel and the pedals a little, let go, and press Next again."
                } else if step > 0, found == nil {
                    error = "Nothing moved far enough. Hold it all the way, then press Next (or Skip)."
                } else {
                    next(now, live)
                }
            }
            .buttonStyle(.primary).disabled(live == nil)
        }
    }

    private func snapshot(_ live: Pads.Connected?) -> [Double?] { (0 ..< 8).map { live?.value($0) } }
    private func plain(_ a: [Double?]) -> [Any] { a.map { $0.map { $0 as Any } ?? NSNull() } }

    private func moved(_ now: [Double?], except: [Int]) -> Int? {
        GameActions.script.call("movedMost", plain(rest), plain(now), except).list.first?.int
    }

    /// The axes found so far; the brake may be the throttle's axis the other way round.
    private var taken: [Int] { (step == 3 ? at.prefix(1) : at[...]).compactMap { $0.flatMap { moved($0, except: []) } } }

    private var result: JSON { GameActions.script.call("wizardResult", plain(rest), at.map { $0.map { plain($0) as Any } ?? NSNull() }) }
    private var steering: Int? { result.list.firstIndex { $0.list.first?.int == 0 } }

    private func next(_ now: [Double?]?, _ live: Pads.Connected?) {
        error = ""
        if step == 0 { rest = now ?? [] } else { at.append(now) }
        step += 1
        if step == Self.steps.count, !(live?.ff == true && live?.gamepad == false && steering != nil) { finish(nil) }
    }

    private func back() {
        error = ""
        if step > 1 { at.removeLast() }
        step -= 1
    }

    private func finish(_ inverted: Bool?) {
        let d = Pads.shared.add(target.name, target.guid)
        Pads.shared.change(d, "wizardDone", result.any, inverted ?? NSNull() as Any)
        dismiss()
    }
}

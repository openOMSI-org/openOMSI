import SwiftUI

private struct SetupChoice: Identifiable {
    var id: String
    var icon: String
    var name: String
    var help: String

    static let looks = [
        SetupChoice(id: "beautiful", icon: "star.fill", name: "Beautiful", help: "The best picture this device can draw at a steady pace"),
        SetupChoice(id: "balanced", icon: "circle.lefthalf.filled", name: "Balanced", help: "A good picture that stays fluid"),
        SetupChoice(id: "smooth", icon: "play.fill", name: "Smooth", help: "Fluid driving first, with a lighter picture"),
    ]
    static let drives = [
        SetupChoice(id: "keyboard", icon: "keyboard", name: "Keyboard", help: ""),
        SetupChoice(id: "mouse", icon: "computermouse", name: "Mouse", help: "The mouse steers, accelerates and brakes"),
        SetupChoice(id: "gamepad", icon: "gamecontroller.fill", name: "Gamepad", help: ""),
        SetupChoice(id: "wheel", icon: "steeringwheel", name: "Steering wheel", help: "Its axes are set up under Controls"),
    ]
    static let styles = [
        SetupChoice(id: "relaxed", icon: "person.fill", name: "Relaxed", help: "Gears by themselves, exact change, no wear and no damage"),
        SetupChoice(id: "omsi", icon: "bus.fill", name: "As in OMSI 2", help: "You give change and passengers complain; no wear"),
        SetupChoice(id: "realistic", icon: "wrench.and.screwdriver.fill", name: "Realistic", help: "Wear, refuelling, passengers who read your destination sign"),
    ]
    static let keep = SetupChoice(id: "", icon: "checkmark", name: "Keep my settings", help: "")
}

private func fill(_ text: String, _ key: String, _ value: String) -> String {
    NSLocalizedString(text, comment: "").replacingOccurrences(of: "{\(key)}", with: value)
}

private func call(_ cmd: String, _ args: [String: Any] = [:]) async throws -> JSON {
    let data = try JSONSerialization.data(withJSONObject: args)
    return try await Task.detached(priority: .userInitiated) {
        let args = try JSONSerialization.jsonObject(with: data) as? [String: Any] ?? [:]
        return try Bridge.api(JSON.self, cmd, args)
    }.value
}

struct AutoSetupBlock: View {
    @Environment(LauncherStore.self) private var store
    @State private var status: JSON?
    @State private var open = false
    @State private var busy = false

    var body: some View {
        let done = status?["done"]?.bool == true
        let gameRuns = store.snapshot.in_game || !store.snapshot.instances.isEmpty
        VStack(alignment: .leading, spacing: 10) {
            SectionTitle("Set up my game")
            Text("A few questions, and every setting fits this device and the way you drive.")
                .font(.inter(12.5)).foregroundStyle(Theme.muted).fixedSize(horizontal: false, vertical: true)
            HStack {
                Button { open = true } label: { Label(done ? "Change" : "Start", systemImage: "slider.horizontal.3") }
                    .buttonStyle(.primary).disabled(busy || gameRuns)
                if done {
                    Button(action: undo) { Label("Restore my previous settings", systemImage: "clock.arrow.circlepath") }
                        .buttonStyle(.secondary).disabled(busy || gameRuns)
                }
                Spacer()
            }
        }
        .padding(.bottom, 4)
        .task(id: open) { if !open { status = try? await call("auto_setup_status") } }
        .sheet(isPresented: $open) { AutoSetupSheet { open = false }.launcherSheet(store) }
    }

    private func undo() {
        busy = true
        Task {
            do {
                store.take(settings: try await call("auto_setup_undo"))
                status = try await call("auto_setup_status")
                store.say(String(localized: "Your previous settings are back"), error: false)
            } catch {
                store.say(error.localizedDescription, error: true)
            }
            busy = false
        }
    }
}

/// Opened by itself once, for a player who has not driven yet.
struct AutoSetupFirstTime: ViewModifier {
    @Environment(LauncherStore.self) private var store
    @AppStorage("auto-setup-offered") private var offered = false
    @State private var open = false

    func body(content: Content) -> some View {
        content
            .task(id: store.snapshot.root_ok && !store.onboarding) {
                guard store.snapshot.root_ok, !store.onboarding, !offered,
                      let st = try? await call("auto_setup_status"), st["new_player"]?.bool == true, st["done"]?.bool != true else { return }
                offered = true
                open = true
            }
            .sheet(isPresented: $open) { AutoSetupSheet { open = false }.launcherSheet(store) }
    }
}

struct AutoSetupSheet: View {
    @Environment(LauncherStore.self) private var store
    /// The first start's stop, from 1: it shows the way itself, and the summary after.
    var stop: Binding<Int>?
    var close: () -> Void
    @State private var ownStep = 0
    @State private var measured = false
    @State private var found: JSON?
    @State private var plans: JSON?
    @State private var look = "balanced"
    @State private var drive = ""
    @State private var style = ""
    @State private var fresh = false
    @State private var busy = false

    #if os(iOS)
    private static let steps = ["look", "style", "end"]
    #else
    private static let steps = ["look", "drive", "style", "end"]
    #endif

    private var step: Int {
        get { stop.map { $0.wrappedValue - 1 } ?? ownStep }
        nonmutating set { if let stop { stop.wrappedValue = newValue + 1 } else { ownStep = newValue } }
    }

    private var question: Font { stop == nil ? .inter(15, .semibold) : .inter(26, .bold) }

    private var keep: [SetupChoice] { fresh ? [] : [SetupChoice.keep] }

    private var wishes: [String: Any] {
        ["look": look, "drive": drive.isEmpty ? NSNull() : drive, "style": style.isEmpty ? NSNull() : style]
    }

    var body: some View {
        let now = Self.steps[step]
        VStack(alignment: .leading, spacing: 14) {
            if stop == nil {
                HStack {
                    Text("Set up my game").font(.inter(17, .semibold))
                    Spacer()
                    Button(action: close) { Image(systemName: "xmark") }
                        .buttonStyle(.secondary).disabled(busy).accessibilityLabel(Text("Close"))
                }
                HStack(spacing: 6) {
                    ForEach(Self.steps.indices, id: \.self) { i in
                        Capsule().fill(i < step ? Theme.ok : i == step ? Theme.accent : Theme.surface3).frame(height: 4)
                    }
                }
                .accessibilityHidden(true)
            }
            Scroll {
                VStack(alignment: .leading, spacing: 10) {
                    switch now {
                    case "look":
                        Text("What matters most to you?").font(question)
                        computer
                        choices(SetupChoice.looks, $look, levels: true)
                    case "drive":
                        Text("What do you drive with?").font(question)
                        choices(SetupChoice.drives + keep, $drive)
                    case "style":
                        Text("How do you like to drive?").font(question)
                        choices(SetupChoice.styles + keep, $style)
                    default:
                        Text("Your settings").font(.inter(15, .semibold))
                        if let plan = plans?[look] { summary(plan) }
                    }
                }
                .frame(maxWidth: .infinity, alignment: .leading)
            }
            HStack {
                if stop == nil { Spacer() }
                if step > 0 || stop != nil { Button("Back") { step -= 1 }.buttonStyle(.secondary).disabled(busy) }
                if stop != nil {
                    Spacer()
                    Button("Next") { if now == "style" { apply() } else { step += 1 } }
                        .buttonStyle(.launcher(.primary, big: true)).disabled(busy || plans == nil)
                } else if now == "end" {
                    Button("Use these settings", action: apply).buttonStyle(.primary).disabled(busy || plans == nil)
                } else {
                    Button("Next") { step += 1 }.buttonStyle(.primary).disabled(plans == nil)
                }
            }
        }
        .padding(stop == nil ? 20 : 24)
        .frame(minWidth: 300, idealWidth: 560, minHeight: 300, idealHeight: 520)
        .background((stop == nil ? Theme.surface : .clear).ignoresSafeArea())
        .task { await measure() }
        .task(id: [measured ? "1" : "", drive, style]) {
            guard measured else { return }
            do { plans = try await call("auto_setup_plans", ["wishes": wishes]) } catch { store.say(error.localizedDescription, error: true) }
        }
    }

    @ViewBuilder private var computer: some View {
        if !measured {
            HStack(spacing: 8) {
                ProgressView().controlSize(.small)
                Text("Measuring this device…").font(.inter(12.5)).foregroundStyle(Theme.muted)
            }
        } else if let gpu = found?["gpu"]?.string {
            Label { Text(verbatim: gpu) } icon: { Image(systemName: "checkmark").foregroundStyle(Theme.ok) }
                .font(.inter(12.5)).foregroundStyle(Theme.muted)
        } else {
            Notice(text: String(localized: "This device could not be measured: the settings start low and your next drive adjusts them."))
        }
    }

    private func choices(_ list: [SetupChoice], _ value: Binding<String>, levels: Bool = false) -> some View {
        LazyVGrid(columns: [stop == nil ? GridItem(.adaptive(minimum: 250), spacing: 8) : GridItem()], spacing: 8) {
            ForEach(list) { c in
                let on = c.id == value.wrappedValue
                Button { value.wrappedValue = c.id } label: {
                    HStack(spacing: 12) {
                        Image(systemName: c.icon).font(.system(size: 18)).frame(width: 26).foregroundStyle(on ? Theme.accent : Theme.text2)
                        VStack(alignment: .leading, spacing: 2) {
                            Text(LocalizedStringKey(c.name)).font(.inter(14, .semibold))
                            if !c.help.isEmpty {
                                Text(LocalizedStringKey(c.help)).font(.inter(12)).foregroundStyle(Theme.muted).multilineTextAlignment(.leading)
                            }
                        }
                        Spacer(minLength: 0)
                        if levels, let level = plans?[c.id]?["preset"]?.string {
                            Text(LocalizedStringKey(level)).font(.inter(12, .semibold))
                        }
                    }
                    .padding(12)
                    .frame(maxWidth: .infinity, minHeight: 58, alignment: .leading)
                    .background(on ? Theme.accentSoft : Theme.surface2, in: RoundedRectangle(cornerRadius: 8))
                    .overlay(RoundedRectangle(cornerRadius: 8).strokeBorder(on ? Theme.accent : .clear, lineWidth: 2))
                    .contentShape(Rectangle())
                }
                .buttonStyle(.padPlain)
                .accessibilityAddTraits(on ? .isSelected : [])
            }
        }
    }

    private func summary(_ plan: JSON) -> some View {
        let all: [JSON] = if case .array(let a) = plan["changes"] ?? .null { a } else { [] }
        // the minimum frame rate would read as a promise
        let changes = all.filter { $0["key"]?.string != "min_fps" }
        return VStack(alignment: .leading, spacing: 10) {
            HStack(alignment: .firstTextBaseline, spacing: 12) {
                Text(LocalizedStringKey(plan["preset"]?.string ?? "")).font(.inter(24, .semibold))
                Text(LocalizedStringKey(SetupChoice.looks.first { $0.id == look }?.help ?? ""))
            }
            Text("Your next drive measures the real frame rate for about a minute and corrects the graphics if needed. You can go back to your current settings at any time.")
                .font(.inter(12.5)).foregroundStyle(Theme.muted).fixedSize(horizontal: false, vertical: true)
            if changes.isEmpty {
                Text("Nothing needed changing").font(.inter(12.5)).foregroundStyle(Theme.muted)
            } else {
                DisclosureGroup(fill("{n} settings change", "n", String(changes.count))) {
                    VStack(alignment: .leading, spacing: 4) {
                        ForEach(changes.indices, id: \.self) { i in
                            let c = changes[i], key = c["key"]?.string ?? ""
                            let from = OptimiseBlock.shown(key, c["from"]), to = OptimiseBlock.shown(key, c["to"])
                            Text(verbatim: "\(OptimiseBlock.label(key)): " + (from.isEmpty ? to : "\(from) → \(to)"))
                                .font(.inter(12.5)).foregroundStyle(Theme.muted)
                        }
                    }
                    .frame(maxWidth: .infinity, alignment: .leading)
                }
            }
        }
    }

    private func measure() async {
        let size = Platform.screenPixels
        let status = try? await call("auto_setup_probe", ["screen": ["width": size.width, "height": size.height, "refresh": size.refresh]])
        let known = if let status { status } else { try? await call("auto_setup_status") }
        if let w = known?["wishes"], w != .null {
            look = w["look"]?.string ?? look
            drive = w["drive"]?.string ?? ""
            style = w["style"]?.string ?? ""
        } else if known?["new_player"]?.bool == true {
            // (nothing of their own to keep yet)
            fresh = true
            if drive.isEmpty, Self.steps.contains("drive") { drive = "keyboard" }
            if style.isEmpty { style = "omsi" }
        }
        found = known?["computer"]
        measured = true
    }

    private func apply() {
        busy = true
        Task {
            do {
                store.take(settings: try await call("auto_setup_apply", ["wishes": wishes]))
                store.say(String(localized: "Your game is set up. Have a good drive!"), error: false)
                close()
            } catch {
                store.say(error.localizedDescription, error: true)
                busy = false
            }
        }
    }
}

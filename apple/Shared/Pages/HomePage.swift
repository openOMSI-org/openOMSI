import SwiftUI

/// The first page (`launcher/ui/js/pages/home.js`): the photo of the moment over the duty as it
/// stands, then what is installed, the way to the other pages and what is new.
struct HomePage: View {
    @Environment(LauncherStore.self) private var store
    @State private var releases = Releases.shared
    @State private var news = false
    @State private var setup = false
    #if os(macOS)
    @State private var wheel: Pads.UntestedWheel?
    // (a key holds a NUL, which a preference may not keep: a tab there)
    @AppStorage("wheel-direction-later") private var later = ""
    #endif

    private static let links: [(Page, LocalizedStringKey)] = [
        (.depot, "Your own buses: each keeps its number plate, its kilometres and the state you left it in."),
        (.multiplayer, "Drive with friends by a code, or on servers that are always on."),
        (.mods, "A bus, a map, scenery, a whole OMSI folder - as a folder or a .zip, .7z or .rar. The original OMSI 2 folder is never written to."),
        (.plugins, "Lua and OMSI plugins in the game's plugins folders. One switched off here is left out of the next game; its files and settings stay."),
        (.controls, "Your wheel, pedals, gamepad or button box: set them up, give their buttons what they do and check that they answer."),
        (.tutorials, "OMSI 2's lessons: driving the bus, the stops, the ticket printer and the timetable."),
    ]

    var body: some View {
        GeometryReader { geo in
            Scroll {
                VStack(spacing: 16) {
                    #if os(macOS)
                    if let wheel { offer(wheel) }
                    #endif
                    HomeHero().frame(minHeight: min(440, max(260, geo.size.height * 0.42)))
                    NextShift()
                    if geo.size.width > 900 {
                        HStack(alignment: .top, spacing: 16) {
                            main
                            side.frame(width: min(400, max(320, geo.size.width * 0.3)))
                        }
                    } else {
                        main
                        side
                    }
                }
                .padding(.horizontal, 24).padding(.top, 20).padding(.bottom, 32)
            }
        }
        .task { if !store.storeBuild { try? await releases.load() } }
        #if os(macOS)
        .task(id: store.snapshot.root_ok) { wheel = await Pads.shared.untestedWheel(store, later: later.split(separator: "|").map { $0.replacingOccurrences(of: "\t", with: "\0") }) }
        #endif
        .sheet(isPresented: $news) { Changelog().launcherSheet(store) }
        .sheet(isPresented: $setup) { AutoSetupSheet { setup = false }.launcherSheet(store) }
    }

    #if os(macOS)
    private func offer(_ w: Pads.UntestedWheel) -> some View {
        HStack(spacing: 10) {
            Text(wheelDirectionText(w.name)).font(.inter(13)).foregroundStyle(Theme.text2).fixedSize(horizontal: false, vertical: true)
                .frame(maxWidth: .infinity, alignment: .leading)
            Button { store.padShown = w.key; store.controlsTab = "devices"; store.page = .controls } label: { Label("Test the direction", systemImage: "steeringwheel") }
                .buttonStyle(.launcher(.primary, small: true))
            Button("Not now") { later += "|" + w.key.replacingOccurrences(of: "\0", with: "\t"); wheel = nil }.buttonStyle(.launcher(.ghost, small: true))
        }
        .padding(.horizontal, 16).padding(.vertical, 12)
        .surface()
    }
    #endif

    private var main: some View {
        VStack(spacing: 16) {
            HStack(spacing: 12) {
                stat("map.fill", store.snapshot.counts.maps, "Maps")
                stat("bus.fill", store.snapshot.counts.vehicles, "Buses")
                stat("point.topleft.down.to.point.bottomright.curvepath.fill", store.snapshot.counts.lines, "Lines")
            }
            LazyVGrid(columns: [GridItem(.adaptive(minimum: 260), spacing: 12)], spacing: 12) {
                ForEach(Self.links, id: \.0) { page, text in link(page, text) }
            }
        }
    }

    private func icon(_ name: String) -> some View {
        Image(systemName: name).font(.system(size: 18, weight: .medium)).foregroundStyle(Theme.accent)
            .frame(width: 44, height: 44)
            .background(Theme.accentSoft, in: RoundedRectangle(cornerRadius: 10, style: .continuous))
    }

    private func stat(_ symbol: String, _ n: Int, _ label: LocalizedStringKey) -> some View {
        HStack(spacing: 14) {
            icon(symbol)
            VStack(alignment: .leading, spacing: 1) {
                Text(n == 0 && store.snapshot.loading_content ? "-" : "\(n)").font(.inter(24, .bold).monospacedDigit())
                Text(label).font(.inter(13)).foregroundStyle(Theme.muted).lineLimit(1)
            }
            Spacer(minLength: 0)
        }
        .padding(.horizontal, 16).padding(.vertical, 14)
        .surface()
        .accessibilityElement(children: .combine)
    }

    private func link(_ page: Page, _ text: LocalizedStringKey) -> some View {
        Button { store.page = page } label: {
            HStack(spacing: 14) {
                icon(page.icon)
                VStack(alignment: .leading, spacing: 3) {
                    Text(page.title).font(.inter(15, .semibold)).foregroundStyle(Theme.text)
                    Text(text).font(.inter(13)).foregroundStyle(Theme.muted).lineLimit(2, reservesSpace: true).multilineTextAlignment(.leading)
                }
                Spacer(minLength: 0)
                Image(systemName: "chevron.right").font(.system(size: 13, weight: .semibold)).foregroundStyle(Theme.muted)
            }
            .padding(16)
            .surface()
            .contentShape(Rectangle())
        }
        .buttonStyle(.padPlain)
    }

    private var side: some View {
        VStack(spacing: 16) {
            if let now = releases.installed {
                card("star.fill", "What's new", now.version) {
                    ForEach(releases.headlines, id: \.self) { line in
                        HStack(alignment: .firstTextBaseline, spacing: 8) {
                            Text(verbatim: "•")
                            Text(verbatim: line).fixedSize(horizontal: false, vertical: true)
                        }
                        .font(.inter(13.5)).foregroundStyle(Theme.text2)
                    }
                    Button { news = true } label: { Label("Show all", systemImage: "clock.arrow.circlepath") }.buttonStyle(.ghost)
                }
            }
            card("slider.horizontal.3", "Graphics") {
                PresetRow(mode: store.setting("graphics")?.string ?? "vanilla_plus")
                Button { setup = true } label: { Label("Set up my game", systemImage: "star.fill") }.buttonStyle(.ghost)
                    .disabled(store.snapshot.in_game || !store.snapshot.instances.isEmpty)
                Button { store.page = .settings } label: { Label("More", systemImage: "slider.horizontal.3") }.buttonStyle(.ghost)
            }
        }
    }

    private func card<Content: View>(_ symbol: String, _ title: LocalizedStringKey, _ note: String? = nil, @ViewBuilder content: () -> Content) -> some View {
        VStack(alignment: .leading, spacing: 10) {
            HStack(spacing: 8) {
                Image(systemName: symbol).font(.system(size: 14)).foregroundStyle(Theme.accent)
                Text(title).font(.inter(15, .semibold))
                if let note { Text(verbatim: note).font(.inter(15)).foregroundStyle(Theme.muted) }
            }
            content()
        }
        .padding(.horizontal, 18).padding(.vertical, 16)
        .frame(maxWidth: .infinity, alignment: .leading)
        .surface()
    }
}

private struct HomeHero: View {
    @Environment(LauncherStore.self) private var store
    @State private var read: (url: URL, cover: CGImage?)?

    var body: some View {
        let c = store.choice
        let url = store.map.flatMap { store.mapPicture($0.file) }
        let cover = Theme.renderFlat ? PictureCache.loadNow(url) : read?.url == url ? read?.cover : nil
        // (nothing while a map's picture is being read; the photo once there is none, or none that can be shown)
        let photo = cover == nil && (url == nil || Theme.renderFlat || read?.url == url)
        VStack(alignment: .leading, spacing: 10) {
            Spacer(minLength: 24)
            if !store.snapshot.config.profile.isEmpty {
                Text(verbatim: store.snapshot.config.profile).font(.inter(14, .semibold)).foregroundStyle(Color(hex: 0xFFB07A)).lineLimit(1)
            }
            Text(verbatim: store.map?.title ?? "openOMSI").font(.inter(56, .bold)).tracking(-1.7).lineLimit(1).minimumScaleFactor(0.5)
            ViewThatFits(in: .horizontal) {
                HStack(spacing: 8) { chips }
                VStack(alignment: .leading, spacing: 8) { chips }
            }
            HStack(spacing: 10) {
                Button { store.page = .drive } label: { Label("Drive", systemImage: "point.topleft.down.to.point.bottomright.curvepath.fill") }
                    .buttonStyle(.launcher(.plain, big: true))
                StartActions()
            }
            .padding(.top, 8)
        }
        .foregroundStyle(.white)
        .padding(.horizontal, 32).padding(.vertical, 28)
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .bottomLeading)
        .background {
            ZStack {
                LinearGradient(colors: [Color(hex: 0x26211C), Color(hex: 0x141414)], startPoint: .topLeading, endPoint: .bottomTrailing)
                if let cover { MapCover(image: cover) } else if photo { PhotoLayer() }
                LinearGradient(stops: [.init(color: .black.opacity(0.7), location: 0), .init(color: .clear, location: 0.55)], startPoint: .bottom, endPoint: .top)
                LinearGradient(stops: [.init(color: .black.opacity(0.8), location: 0), .init(color: .black.opacity(0.4), location: 0.55), .init(color: .black.opacity(0.05), location: 1)], startPoint: .leading, endPoint: .trailing)
            }
        }
        .overlay(alignment: .topTrailing) { if photo { PhotoCredit().padding(.horizontal, 16).padding(.top, 12) } }
        .clipShape(RoundedRectangle(cornerRadius: Theme.radius, style: .continuous))
        .accessibilityElement(children: .contain)
        .accessibilityLabel(Text(c.free ? "Free drive" : "Duty"))
        .task(id: url) {
            guard let url else { return }
            let cover = await PictureCache.load(url)
            if !Task.isCancelled { read = (url, cover) }
        }
    }

    @ViewBuilder private var chips: some View {
        if let b = store.bus { chip("bus.fill", b.name) }
        chip("point.topleft.down.to.point.bottomright.curvepath.fill", store.dutyTitle)
        chip("clock.fill", "\(store.choice.hhmm), \(store.dateTitle)")
        chip("cloud.fill", store.weatherTitle)
    }

    private func chip(_ symbol: String, _ text: String) -> some View {
        HStack(spacing: 7) {
            Image(systemName: symbol).font(.system(size: 12))
            Text(verbatim: text).font(.inter(13.5, .medium)).lineLimit(1)
        }
        .padding(.horizontal, 12).padding(.vertical, 6)
        .background(.ultraThinMaterial, in: Capsule())
        .fixedSize()
    }
}

/// Continue and Start, side by side; Continue comes first while a duty is still under way.
struct StartActions: View {
    @Environment(LauncherStore.self) private var store

    var body: some View {
        let running = store.snapshot.instances.filter { $0.running != false }.count
        let saved = store.choice.lan_mode == "join" ? [] : store.snapshot.saved
        let resume = saved.contains { $0.name == "Last situation" }
        HStack(spacing: 10) {
            if running > 0 {
                Button(tr("{n} game(s) running", ["n": "\(running)"])) { store.page = .games }.buttonStyle(.padPlain).font(.inter(12.5))
            }
            if !saved.isEmpty { ContinueButton(saved: saved, kind: resume ? .primary : .plain) }
            StartButton(kind: resume ? .plain : .primary, wide: false)
        }
        .fixedSize()
    }
}

private struct ContinueButton: View {
    @Environment(LauncherStore.self) private var store
    var saved: [SavedSituation]
    var kind: LauncherButtonStyle.Kind
    @State private var open = false
    @State private var deleting: SavedSituation?

    var body: some View {
        Button { open = true } label: { Label("Continue", systemImage: "clock.arrow.circlepath") }
            .buttonStyle(.launcher(kind, big: true))
            .popover(isPresented: $open, arrowEdge: .top) {
                Scroll {
                    VStack(spacing: 0) {
                        ForEach(Array(saved.enumerated()), id: \.offset) { i, s in
                            HStack(spacing: 2) {
                                ListItem(title: String(localized: String.LocalizationValue(s.name)), subtitle: Date(timeIntervalSince1970: TimeInterval(s.saved)).formatted(date: .abbreviated, time: .shortened), icon: "play.fill", selected: false) {
                                    open = false
                                    if !store.starting { store.continueLast(pick: i) }
                                }
                                SaveMenu(save: s) { deleting = s }
                            }
                        }
                    }
                    .padding(8)
                }
                .frame(width: 340).frame(maxHeight: 420)
                .modifier(SaveDelete(item: $deleting))
                .background(Theme.surface)
                .launcherSheet(store)
            }
    }
}

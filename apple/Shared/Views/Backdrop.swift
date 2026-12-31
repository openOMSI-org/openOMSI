import ImageIO
import SwiftUI

/// The background photos of the V2 look (`launcher/ui/js/backdrop.js`): each once, then the last one stays.
@MainActor
@Observable
final class Photos {
    static let shared = Photos()

    struct Photo {
        var id: Int
        var image: CGImage
        var credit: String?
    }

    private struct Reply: Decodable { var path: String; var credit: String? }

    private(set) var photo: Photo?
    @ObservationIgnored private var shownAt = Date.distantPast
    @ObservationIgnored private var ended = false
    @ObservationIgnored private var busy = false

    /// Changes the photo while its view is on screen; not while a game runs.
    func run(_ store: LauncherStore) async {
        while !Task.isCancelled, !ended {
            let left = 20 + shownAt.timeIntervalSinceNow
            if photo != nil, left > 0 {
                try? await Task.sleep(for: .seconds(left))
            } else if busy || store.snapshot.instances.contains(where: { $0.running != false }) {
                try? await Task.sleep(for: .seconds(1))
            } else {
                await next()
            }
        }
    }

    private func next() async {
        busy = true
        defer { busy = false }
        for _ in 0 ..< 8 {
            do {
                let (image, credit) = try await offMain { () -> (CGImage?, String?) in
                    let r = try Bridge.get(Reply.self, "photo")
                    return (Self.read(URL(fileURLWithPath: r.path)), r.credit)
                }
                guard let image else { continue }
                photo = Photo(id: (photo?.id ?? 0) + 1, image: image, credit: credit)
                shownAt = Date()
                return
            } catch {
                break
            }
        }
        ended = true
    }

    nonisolated private static func read(_ url: URL) -> CGImage? {
        guard let src = CGImageSourceCreateWithURL(url as CFURL, nil) else { return nil }
        let opts: [CFString: Any] = [kCGImageSourceCreateThumbnailFromImageAlways: true, kCGImageSourceThumbnailMaxPixelSize: 2400, kCGImageSourceCreateThumbnailWithTransform: true]
        return CGImageSourceCreateThumbnailAtIndex(src, 0, opts as CFDictionary)
    }
}

/// The photo of the moment, filling its frame; the next one fades in over it.
struct PhotoLayer: View {
    @Environment(LauncherStore.self) private var store
    @Environment(\.accessibilityReduceMotion) private var still
    @Environment(\.scenePhase) private var phase
    @State private var photos = Photos.shared

    var body: some View {
        Color.clear
            .overlay {
                if let p = photos.photo {
                    Image(decorative: p.image, scale: 1).resizable().scaledToFill()
                        .id(p.id)
                        .zIndex(Double(p.id))
                        .transition(.asymmetric(insertion: .opacity, removal: .opacity.animation(.linear(duration: 0.01).delay(0.75))))
                }
            }
            .clipped()
            .animation(still ? nil : .easeInOut(duration: 0.75), value: photos.photo?.id)
            .allowsHitTesting(false)
            .accessibilityHidden(true)
            .task(id: phase == .background) { if phase != .background { await photos.run(store) } }
    }
}

/// The chosen map's own picture; it is small (370 x 280 in OMSI 2), so sharp over a blurred one.
struct MapCover: View {
    var url: URL?
    @State private var image: CGImage?

    var body: some View {
        Color.clear
            .overlay {
                if let image = image ?? (Theme.renderFlat ? PictureCache.loadNow(url) : nil) {
                    Image(decorative: image, scale: 1).resizable().scaledToFill().blur(radius: 18, opaque: true).brightness(-0.15)
                }
            }
            .overlay(alignment: .trailing) {
                if let image = image ?? (Theme.renderFlat ? PictureCache.loadNow(url) : nil) {
                    Image(decorative: image, scale: 1).resizable().scaledToFit()
                        .mask { LinearGradient(stops: [.init(color: .clear, location: 0), .init(color: .black, location: 0.35)], startPoint: .leading, endPoint: .trailing) }
                }
            }
            .clipped()
            .allowsHitTesting(false)
            .accessibilityHidden(true)
            .task(id: url) { image = await PictureCache.load(url) }
    }
}

struct PhotoCredit: View {
    @State private var photos = Photos.shared

    var body: some View {
        if let by = photos.photo?.credit {
            Text(tr("Community photo by: \"{author}\"", ["author": by])).font(.inter(11)).foregroundStyle(.white.opacity(0.62)).lineLimit(1).allowsHitTesting(false)
        }
    }
}

/// The photo behind a page, under a veil of the page's colour.
struct Backdrop: View {
    var body: some View {
        PhotoLayer().opacity(0.55)
            .overlay {
                LinearGradient(stops: [.init(color: Theme.bg.opacity(0.82), location: 0), .init(color: Theme.bg.opacity(0.3), location: 0.7), .init(color: Theme.bg.opacity(0.12), location: 1)], startPoint: .leading, endPoint: .trailing)
            }
            .overlay {
                LinearGradient(stops: [.init(color: Theme.bg, location: 0.08), .init(color: Theme.bg.opacity(0.55), location: 0.55), .init(color: Theme.bg.opacity(0.15), location: 1)], startPoint: .bottom, endPoint: .top)
            }
            .overlay(alignment: .bottomTrailing) { PhotoCredit().padding(.trailing, 24).padding(.bottom, 4) }
            .ignoresSafeArea()
    }
}

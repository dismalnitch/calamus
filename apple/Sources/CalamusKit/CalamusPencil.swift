// How wide PencilKit draws its ink, so a stroke kept from it is drawn the
// same width it was drawn live.
//
// A PencilKit stroke's points carry a size, but PencilKit doesn't draw
// its ink that wide: at the default pen the two agree, and past it the
// line drawn is close to twice as wide (a point size of 10.8 draws about
// 17.5 points). The rule isn't documented and could change with iOS, so
// it's measured, not written down: PencilKit draws a short straight
// stroke of each size once, off screen, and how much of a column across
// it is covered is the width it draws. Kept per tenth of a point.
#if os(iOS)
import PencilKit
import UIKit

@MainActor
public enum CalamusPencil {
    private struct Key: Hashable {
        let ink: PKInk.InkType
        let tenths: Int
    }

    private static var drawn: [Key: Double] = [:]

    /// How wide PencilKit draws `ink` whose points are `size` wide.
    public static func drawnWidth(pointSize size: Double, ink: PKInk.InkType = .monoline) -> Double {
        let key = Key(ink: ink, tenths: Int((size * 10).rounded()))
        if let w = drawn[key] { return w }
        let w = measure(Double(key.tenths) / 10, ink: ink)
        drawn[key] = w
        return w
    }

    /// The width a stroke was drawn at: its points' sizes, averaged, as
    /// PencilKit draws its ink.
    public static func drawnWidth(of stroke: PKStroke) -> Double {
        var sum = 0.0
        var count = 0.0
        for p in stroke.path {
            sum += Double(p.size.width)
            count += 1
        }
        return drawnWidth(pointSize: count > 0 ? sum / count : 2, ink: stroke.ink.inkType)
    }

    private static func measure(_ size: Double, ink: PKInk.InkType) -> Double {
        guard size > 0 else { return 0 }
        let points = (0...20).map { i in
            PKStrokePoint(location: CGPoint(x: 20 + Double(i) * 10, y: 60), timeOffset: Double(i) * 0.01,
                          size: CGSize(width: size, height: size), opacity: 1, force: 1, azimuth: 0, altitude: .pi / 2)
        }
        let stroke = PKStroke(ink: PKInk(ink, color: .black),
                              path: PKStrokePath(controlPoints: points, creationDate: Date()))
        let scale = 4.0
        let image = PKDrawing(strokes: [stroke]).image(from: CGRect(x: 0, y: 0, width: 240, height: 120), scale: scale)
        guard let cg = image.cgImage, let data = cg.dataProvider?.data, let bytes = CFDataGetBytePtr(data),
              cg.bitsPerPixel >= 8 else { return size }
        let bpp = cg.bitsPerPixel / 8
        let alpha: Int = switch cg.alphaInfo {
        case .premultipliedFirst, .first, .noneSkipFirst: 0
        default: bpp - 1
        }
        // Coverage down the middle column: the edges' partly covered
        // pixels count for what they cover, against the ink's own
        // opacity (a highlighter's is less than whole).
        let x = cg.width / 2
        var covered = 0.0
        var peak = 0.0
        for y in 0..<cg.height {
            let a = Double(bytes[y * cg.bytesPerRow + x * bpp + alpha]) / 255
            covered += a
            peak = max(peak, a)
        }
        let width = peak > 0 ? covered / peak / scale : 0
        return width > 0 ? width : size
    }
}
#endif

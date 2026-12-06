// The tool in hand for ink on the text, and how the host's clipboard
// reaches it. A host with a pen menu of its own sets `CalamusPen.tool`
// (CalamusStyle has the pen's colour and width); the editor does the rest:
// the eraser cuts strokes where it crosses them, the stroke eraser takes
// whole strokes, and the lasso picks strokes to copy, cut or delete.
//
// Cutting a stroke takes it off and adds back the pieces left, each bound
// to the text again as a new stroke would be.
import CalamusFFI
import CoreGraphics
import Foundation

/// What a touch on the text does with ink.
public enum CalamusInkTool: Sendable, Equatable {
    /// Draws (in CalamusStyle's colour and width).
    case pen
    /// Cuts strokes where it passes, this wide in points.
    case eraser(width: Double)
    /// Takes whole strokes it touches.
    case strokeEraser
    /// Picks strokes, for Copy, Cut and Delete.
    case lasso
}

/// A stroke on its way to or from the host's clipboard: its points in the
/// text's space, its width and colour (0xRRGGBBAA).
public struct CalamusInkClip: Sendable, Equatable {
    public var points: [InkPoint]
    public var width: Double
    public var color: UInt32

    public init(points: [InkPoint], width: Double, color: UInt32) {
        self.points = points
        self.width = width
        self.color = color
    }
}

@MainActor
public enum CalamusPen {
    /// The tool in hand. Read when a touch begins.
    public static var tool: CalamusInkTool = .pen
    /// Copy: the host puts the strokes on its clipboard.
    public static var copy: (([CalamusInkClip]) -> Void)?
    /// The lasso was used on a text: the host keeps `paste` to call when
    /// its Paste is chosen, with the strokes it has (placed where the lasso
    /// was).
    public static var lassoUsed: ((_ paste: @escaping ([CalamusInkClip]) -> Void) -> Void)?
    /// Ink began on a text (the Pencil touched it, or a finger with Draw
    /// with Finger on): the host can bring up its pen menu.
    public static var picked: (() -> Void)?
}

/// Cutting and hit-testing strokes in the text's space.
enum CalamusInkCut {
    static func distance(_ p: CGPoint, _ a: CGPoint, _ b: CGPoint) -> CGFloat {
        let dx = b.x - a.x, dy = b.y - a.y
        let len2 = dx * dx + dy * dy
        guard len2 > 0 else { return hypot(p.x - a.x, p.y - a.y) }
        let t = max(0, min(1, ((p.x - a.x) * dx + (p.y - a.y) * dy) / len2))
        return hypot(p.x - (a.x + t * dx), p.y - (a.y + t * dy))
    }

    static func distance(_ p: CGPoint, toPath path: [CGPoint]) -> CGFloat {
        guard let f = path.first else { return .infinity }
        if path.count == 1 { return hypot(p.x - f.x, p.y - f.y) }
        return (1..<path.count).map { distance(p, path[$0 - 1], path[$0]) }.min() ?? .infinity
    }

    static func point(_ p: InkPoint) -> CGPoint { CGPoint(x: p.x, y: p.y) }

    /// Points no further apart than `step`, so a cut lands where the eraser crossed.
    static func dense(_ points: [InkPoint], step: Double = 1.5) -> [InkPoint] {
        guard points.count > 1 else { return points }
        var out = [points[0]]
        for (a, b) in zip(points, points.dropFirst()) {
            let n = Int((hypot(b.x - a.x, b.y - a.y) / step).rounded(.up))
            if n > 1 {
                for k in 1..<n {
                    let t = Double(k) / Double(n)
                    out.append(InkPoint(x: a.x + (b.x - a.x) * t, y: a.y + (b.y - a.y) * t,
                                        pressure: a.pressure + (b.pressure - a.pressure) * Float(t),
                                        time: a.time + (b.time - a.time) * Float(t)))
                }
            }
            out.append(b)
        }
        return out
    }

    /// Does the path, `radius` either side, touch the stroke?
    static func touches(_ points: [InkPoint], width: Double, path: [CGPoint], radius: CGFloat) -> Bool {
        let reach = radius + width / 2
        let pts = points.map(point)
        if pts.count == 1, let p = pts.first { return distance(p, toPath: path) <= reach }
        for i in 1..<max(pts.count, 1) {
            if path.contains(where: { distance($0, pts[i - 1], pts[i]) <= reach }) { return true }
            if path.count > 1, distance(pts[i], toPath: path) <= reach { return true }
        }
        return false
    }

    /// The runs of a stroke the eraser didn't reach, or nil if it reached
    /// none of it (`touches` reaches further, to the ink's edge).
    static func cut(_ points: [InkPoint], width: Double, path: [CGPoint], radius: CGFloat) -> [[InkPoint]]? {
        var pieces: [[InkPoint]] = [[]]
        var reached = false
        for p in dense(points) {
            if distance(point(p), toPath: path) <= radius + width / 4 {
                reached = true
                if !(pieces.last?.isEmpty ?? true) { pieces.append([]) }
            } else {
                pieces[pieces.count - 1].append(p)
            }
        }
        return reached ? pieces.filter { $0.count > 1 } : nil
    }

    static func contains(_ lasso: [CGPoint], _ p: CGPoint) -> Bool {
        guard lasso.count > 2 else { return false }
        var inside = false
        var j = lasso.count - 1
        for i in 0..<lasso.count {
            let a = lasso[i], b = lasso[j]
            if (a.y > p.y) != (b.y > p.y), p.x < (b.x - a.x) * (p.y - a.y) / (b.y - a.y) + a.x { inside.toggle() }
            j = i
        }
        return inside
    }

    /// Most of the stroke's points are inside the lasso.
    static func lassoed(_ points: [InkPoint], by lasso: [CGPoint]) -> Bool {
        guard !points.isEmpty else { return false }
        let inside = points.filter { contains(lasso, point($0)) }.count
        return Double(inside) >= Double(points.count) * 0.6
    }

    static func bounds(_ points: [InkPoint]) -> CGRect? {
        guard let f = points.first else { return nil }
        return points.dropFirst().reduce(CGRect(x: f.x, y: f.y, width: 0, height: 0)) {
            $0.union(CGRect(x: $1.x, y: $1.y, width: 0, height: 0))
        }
    }

    /// The stroke a tap or a click at `p` lands on: the nearest whose ink
    /// passes within `reach` of it.
    static func hit(_ strokes: [InkStroke], at p: CGPoint, reach: CGFloat) -> UInt64? {
        var best: (id: UInt64, d: CGFloat)?
        for s in strokes {
            let d = distance(p, toPath: s.points.map(point)) - s.width / 2
            if d <= reach, d < (best?.d ?? .infinity) { best = (s.id, d) }
        }
        return best?.id
    }
}

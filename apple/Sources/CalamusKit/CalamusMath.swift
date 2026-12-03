// Equations, set by Typst in Calamus's core (calamus-math) and drawn here
// from the paths it hands over: glyphs come outlined, rules and radicals as
// strokes. Nothing here knows a font, so an equation draws the same on
// iPad and Mac (SwiftUI's Canvas, CGPath).
import CoreGraphics
import Foundation
import SwiftUI
import CalamusFFI

public typealias CalamusMathFace = MathFace
public typealias CalamusMathSyntax = MathSyntax

/// An equation, set: its size, first baseline and paths, in points; or
/// why it couldn't be set.
public struct CalamusMathPicture: @unchecked Sendable {
    public let size: CGSize
    public let baseline: CGFloat
    /// Each shape's path, and how it's painted.
    let shapes: [(path: CGPath, fill: MathPaint?, stroke: MathStroke?)]
    /// Typst's (or MiTeX's) messages, where it couldn't be set.
    public let problems: [String]

    public var isEmpty: Bool { shapes.isEmpty }

    init(_ d: MathDrawing) {
        size = CGSize(width: d.width, height: d.height)
        baseline = d.baseline
        problems = d.problems.map(\.message)
        shapes = d.shapes.map { s in
            let p = CGMutablePath()
            for seg in s.path {
                switch seg {
                case let .move(x, y): p.move(to: CGPoint(x: x, y: y))
                case let .line(x, y): p.addLine(to: CGPoint(x: x, y: y))
                case let .quad(x1, y1, x, y): p.addQuadCurve(to: CGPoint(x: x, y: y), control: CGPoint(x: x1, y: y1))
                case let .cubic(x1, y1, x2, y2, x, y):
                    p.addCurve(to: CGPoint(x: x, y: y), control1: CGPoint(x: x1, y: y1), control2: CGPoint(x: x2, y: y2))
                case .close: p.closeSubpath()
                }
            }
            return (p, s.fill, s.stroke)
        }
    }

    /// Sets `source` at `size` points. Pictures are kept, so asking again
    /// for the same equation (each redraw, each keystroke elsewhere) is a
    /// lookup.
    @MainActor
    public static func set(_ source: String, syntax: CalamusMathSyntax = .tex,
                           face: CalamusMathFace = .newComputerModern, size: CGFloat,
                           display: Bool = true) -> CalamusMathPicture {
        let key = Key(source: source, syntax: syntax, face: face, size: size, display: display)
        if let kept = cache[key] { return kept }
        let picture = CalamusMathPicture(setEquation(source: source, syntax: syntax, face: face, size: Double(size), display: display))
        // Refused only because earlier equations ran past the time limit
        // and are still finishing: asked again later, it may set.
        if picture.problems.contains(where: { $0.hasPrefix("still finishing") }) { return picture }
        if cache.count > 256 { cache.removeAll(keepingCapacity: true) }
        cache[key] = picture
        return picture
    }

    /// Uses the CeTZ package in `folder` (`typst.toml` at its top) for
    /// skeletal structures in place of the bundled one, or the bundled one
    /// again for `nil`. CeTZ is LGPL, so whoever has the app may use their
    /// own; only CeTZ is swapped, and Typst runs it sandboxed: it can draw
    /// structures wrongly, not reach anything else, and an equation that
    /// takes over 2 s comes back as a problem. Returns how many files it
    /// read.
    @MainActor @discardableResult
    public static func replaceCetz(with folder: URL?) throws -> Int {
        let count = try mathReplaceCetz(directory: folder?.path(percentEncoded: false))
        cache.removeAll()
        return Int(count)
    }

    private struct Key: Hashable {
        let source: String
        let syntax: CalamusMathSyntax
        let face: CalamusMathFace
        let size: CGFloat
        let display: Bool
    }
    @MainActor private static var cache: [Key: CalamusMathPicture] = [:]

    /// Draws it with its top-left at `origin`, in `color` where Typst left
    /// the colour to the text.
    public func draw(in ctx: CGContext, at origin: CGPoint = .zero, color: CGColor) {
        ctx.saveGState()
        ctx.translateBy(x: origin.x, y: origin.y)
        for shape in shapes {
            if let fill = shape.fill {
                ctx.setFillColor(Self.cgColor(fill, text: color))
                ctx.addPath(shape.path)
                ctx.fillPath(using: .winding)
            }
            if let stroke = shape.stroke {
                ctx.setStrokeColor(Self.cgColor(stroke.paint, text: color))
                ctx.setLineWidth(stroke.width)
                ctx.setLineCap(stroke.round ? .round : .butt)
                ctx.addPath(shape.path)
                ctx.strokePath()
            }
        }
        ctx.restoreGState()
    }

    static func cgColor(_ paint: MathPaint, text: CGColor) -> CGColor {
        switch paint {
        case .text: text
        case let .color(r, g, b, a):
            CGColor(srgbRed: CGFloat(r) / 255, green: CGFloat(g) / 255, blue: CGFloat(b) / 255, alpha: CGFloat(a) / 255)
        }
    }
}

/// An equation drawn from its source, set by Typst. It's as big as it
/// draws; place it where it goes. While it can't be set (half typed, say)
/// it draws nothing.
public struct CalamusEquation: View {
    let picture: CalamusMathPicture
    let color: Color

    public init(_ source: String, syntax: CalamusMathSyntax = .tex, face: CalamusMathFace = .newComputerModern,
                size: CGFloat, color: Color = .primary) {
        picture = CalamusMathPicture.set(source, syntax: syntax, face: face, size: size)
        self.color = color
    }

    public var body: some View {
        Canvas { context, _ in
            for shape in picture.shapes {
                let path = Path(shape.path)
                if let fill = shape.fill {
                    context.fill(path, with: .color(Self.color(fill, text: color)), style: FillStyle(eoFill: false))
                }
                if let stroke = shape.stroke {
                    context.stroke(path, with: .color(Self.color(stroke.paint, text: color)),
                                   style: StrokeStyle(lineWidth: stroke.width, lineCap: stroke.round ? .round : .butt))
                }
            }
        }
        .frame(width: picture.size.width, height: picture.size.height)
        .accessibilityHidden(true)
    }

    static func color(_ paint: MathPaint, text: Color) -> Color {
        switch paint {
        case .text: text
        case let .color(r, g, b, a): Color(.sRGB, red: Double(r) / 255, green: Double(g) / 255, blue: Double(b) / 255, opacity: Double(a) / 255)
        }
    }
}

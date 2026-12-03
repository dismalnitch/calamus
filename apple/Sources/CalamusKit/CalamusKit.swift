// CalamusKit's own pieces that aren't a view: the bridge's types, passed
// on so a host needs only `import CalamusKit`, and the editor's settings.
@_exported import CalamusFFI
import Foundation
import SwiftUI

/// An on-or-off setting of the editor's, kept on the device.
public struct CalamusSetting: Sendable {
    /// Where it's kept in `UserDefaults`.
    public let key: String
    public let title: String
    public let fallback: Bool

    public nonisolated var isOn: Bool {
        get { UserDefaults.standard.object(forKey: key) as? Bool ?? fallback }
        nonmutating set { UserDefaults.standard.set(newValue, forKey: key) }
    }
}

public enum CalamusSettings {
    /// Cursor Stays Put: everything typed goes in at the cursor, and the
    /// writer steps out of a phrase that runs the other way themself. A
    /// host that lists its settings declares one with the same key.
    public nonisolated static let cursorStaysPut = CalamusSetting(
        key: "calamus.cursorStaysPut", title: "Cursor Stays Put", fallback: false)

    /// Draw with a finger: a finger on the text draws ink instead of
    /// selecting, for an iPad without a Pencil (and for the simulator).
    /// Off, only the Pencil draws.
    public nonisolated static let drawWithFinger = CalamusSetting(
        key: "calamus.drawWithFinger", title: "Draw with Finger", fallback: false)
}

/// The colours the editor draws in. A host with a look of its own sets
/// them once, before any editor is shown; they should be dynamic colours
/// if the host has day and night.
public enum CalamusStyle {
    /// The text.
    public static var text: Color = .primary
    /// Behind every match of what's being looked for (`DocumentHandle.find`).
    public static var found: Color = .yellow.opacity(0.32)
    /// Behind the match that's selected.
    public static var foundCurrent: Color = .orange.opacity(0.55)
    /// The placeholder shown while the text is empty.
    public static var placeholder: Color = .secondary
    /// New ink on the text, as 0xRRGGBBAA.
    public static var ink: UInt32 = 0x2F6F_DBFF
    /// How wide new ink is, in points.
    public static var inkWidth: Double = 2
    /// How much new ink is steadied as it's drawn, in points: the length of
    /// the string the pen drags the line on. Wobbles smaller than this
    /// don't show, so a shaky underline still reads as one. 0 draws exactly
    /// what the pen did.
    public static var inkStability: Double = 4
    /// How far past each side of the text ink can be drawn, in points: room
    /// for a bar beside the lines. Touches there belong to the text view, so
    /// keep it clear of whatever sits beside the text.
    public static var inkMargin: Double = 24
    /// How ink kept in a colour shows now, as 0xRRGGBBAA: a host whose
    /// pages turn dark at night turns ink with them, so ink written by day
    /// still reads at night. Stored colours never change. After changing
    /// what this does, call `inkShownChanged()`.
    public static var inkShown: (UInt32) -> UInt32 = { $0 }

    /// Posted by `inkShownChanged()`: every text view draws its ink again.
    public static let inkShownNotification = Notification.Name("CalamusStyle.inkShown")

    /// Redraws ink on every text view, after `inkShown` turns colours a
    /// different way (the host's pages went dark, or light).
    public static func inkShownChanged() {
        NotificationCenter.default.post(name: inkShownNotification, object: nil)
    }
}

/// What's being looked for, drawn behind the text the same way on every
/// platform: every match, the selected one stronger.
enum CalamusFound {
    static func draw(_ editor: CalamusEditor, found: CGColor, current: CGColor, in ctx: CGContext) {
        let ranges = editor.found()
        guard !ranges.isEmpty else { return }
        let selected = editor.foundCurrent().map(Int.init)
        for (i, range) in ranges.enumerated() {
            ctx.setFillColor(i == selected ? current : found)
            for r in editor.selectionRects(range: range) {
                let box = CGRect(x: r.x, y: r.y, width: r.width, height: r.height).insetBy(dx: -1.5, dy: 1)
                ctx.addPath(CGPath(roundedRect: box, cornerWidth: 3, cornerHeight: 3, transform: nil))
                ctx.fillPath()
            }
        }
    }

    /// Round the selected match, with a couple of lines either side: what
    /// to scroll into view.
    static func currentBox(_ editor: CalamusEditor, lineHeight: CGFloat) -> CGRect? {
        guard let i = editor.foundCurrent().map(Int.init) else { return nil }
        let ranges = editor.found()
        guard ranges.indices.contains(i) else { return nil }
        let rects = editor.selectionRects(range: ranges[i]).map { CGRect(x: $0.x, y: $0.y, width: $0.width, height: $0.height) }
        guard let first = rects.first else { return nil }
        return rects.dropFirst().reduce(first) { $0.union($1) }.insetBy(dx: 0, dy: -2 * lineHeight)
    }

    /// How many matches there are, and which is selected.
    static func state(_ editor: CalamusEditor?) -> (count: Int, current: Int?) {
        guard let editor, editor.findTerm() != nil else { return (0, nil) }
        return (editor.found().count, editor.foundCurrent().map(Int.init))
    }
}

/// Ink on the text, drawn the same way on every platform: a smooth path
/// through each stroke's points, round at the ends.
enum CalamusInk {
    static func path(_ points: [InkPoint]) -> CGPath {
        let path = CGMutablePath()
        guard let first = points.first else { return path }
        path.move(to: CGPoint(x: first.x, y: first.y))
        if points.count == 1 {
            path.addLine(to: CGPoint(x: first.x + 0.01, y: first.y))
            return path
        }
        // Through the midpoints, with each point as a control: smooth, and
        // still through the stroke's ends.
        for i in 1..<points.count {
            let p = CGPoint(x: points[i - 1].x, y: points[i - 1].y)
            let q = CGPoint(x: points[i].x, y: points[i].y)
            path.addQuadCurve(to: CGPoint(x: (p.x + q.x) / 2, y: (p.y + q.y) / 2), control: p)
        }
        if let last = points.last { path.addLine(to: CGPoint(x: last.x, y: last.y)) }
        return path
    }

    static func color(_ rgba: UInt32) -> CGColor {
        CGColor(
            red: CGFloat((rgba >> 24) & 0xFF) / 255, green: CGFloat((rgba >> 16) & 0xFF) / 255,
            blue: CGFloat((rgba >> 8) & 0xFF) / 255, alpha: CGFloat(rgba & 0xFF) / 255)
    }

    /// Draws strokes on a layer of its own, which reaches past its view's
    /// sides by `CalamusStyle.inkMargin`, so ink in the margin shows.
    final class Layer: NSObject, CALayerDelegate {
        let layer = CALayer()
        var strokes: [InkStroke] = [] { didSet { layer.setNeedsDisplay() } }
        private var margin: CGFloat = 0

        override init() {
            super.init()
            layer.delegate = self
            layer.needsDisplayOnBoundsChange = true
            NotificationCenter.default.addObserver(
                self, selector: #selector(redraw), name: CalamusStyle.inkShownNotification, object: nil)
        }

        /// Fits the layer to a view's bounds, plus the margin.
        func fit(_ bounds: CGRect, scale: CGFloat) {
            margin = CalamusStyle.inkMargin
            layer.contentsScale = scale
            layer.frame = bounds.insetBy(dx: -margin, dy: -margin)
        }

        func draw(_ layer: CALayer, in ctx: CGContext) {
            ctx.translateBy(x: margin, y: margin)
            CalamusInk.draw(strokes, in: ctx)
        }

        func action(for layer: CALayer, forKey event: String) -> CAAction? { NSNull() }

        @objc func redraw() {
            layer.setNeedsDisplay()
        }
    }

    /// Every stroke, oldest first so the newest is on top.
    static func draw(_ strokes: [InkStroke], in ctx: CGContext) {
        ctx.saveGState()
        ctx.setLineCap(.round)
        ctx.setLineJoin(.round)
        for s in strokes {
            ctx.addPath(path(s.points))
            ctx.setStrokeColor(color(CalamusStyle.inkShown(s.color)))
            ctx.setLineWidth(s.width)
            ctx.strokePath()
        }
        ctx.restoreGState()
    }
}

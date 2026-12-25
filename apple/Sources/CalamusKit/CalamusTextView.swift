// A text block edited in Calamus: the text, selection, marked text and
// layout live in Rust (`CalamusEditor`, ffi/src/editor.rs).
// This view adapts UIKit's text input to it and draws the glyphs it hands
// back, in the same font files it shaped with.
//
// A walking skeleton. This is the iPad's view; the Mac's is
// `CalamusTextViewMac.swift`. Hebrew runs from the right, alone or mixed
// with text that doesn't, and the arrow keys go the way they point. Where
// two pieces of text that run different ways meet, two places share a
// spot; a flag on the cursor shows which it's at (`CalamusSideFlag`), a
// tap on the flag or the shortcut bar's button switches between them, and
// a touch there takes the one the keyboard types on. One font and its fallbacks; no undo.
#if os(iOS)
import CoreText
import CalamusFFI
import PencilKit
import SwiftUI
import UIKit

/// A place in the text: an offset in UTF-16, and which of its two places
/// where it has two. After a line broken with no space, `upstream` is the
/// end of that line and not the start of the next.
final class CalamusPosition: UITextPosition {
    let offset: Int
    let upstream: Bool
    /// Whether which side it's on was chosen: by an arrow key stepping
    /// there, or by the editor. A touch isn't: where two places share
    /// its spot, the keyboard says which it meant.
    let settled: Bool
    init(_ offset: Int, upstream: Bool = false, settled: Bool = false) {
        self.offset = offset; self.upstream = upstream; self.settled = settled
    }
    convenience init(_ place: EditPlace, settled: Bool = false) {
        self.init(Int(place.offset), upstream: place.affinity == .upstream, settled: settled)
    }
}

final class CalamusRange: UITextRange {
    let lower: Int
    let upper: Int
    /// For an empty range, the cursor: which of its offset's places, and
    /// whether that was chosen.
    let upstream: Bool
    let settled: Bool
    init(_ a: Int, _ b: Int, upstream: Bool = false, settled: Bool = false) {
        lower = min(a, b); upper = max(a, b)
        self.upstream = upstream && a == b
        self.settled = settled && a == b
    }
    // A range of text starts with its first character and ends with its
    // last: its start is that offset's downstream place, its end the
    // upstream one. They're different places wherever an offset has two.
    // A Hebrew word's end is at its left; without this, UIKit is told
    // it's on the word's right, where the text after it begins, and a
    // tap by the word's first letter lands at its end.
    override var start: UITextPosition { CalamusPosition(lower, upstream: isEmpty && upstream, settled: settled) }
    override var end: UITextPosition { CalamusPosition(upper, upstream: isEmpty ? upstream : true, settled: settled) }
    override var isEmpty: Bool { lower == upper }
}

final class CalamusSelectionRect: UITextSelectionRect {
    private let r: CGRect
    private let first: Bool
    private let last: Bool
    init(_ r: CGRect, first: Bool, last: Bool) { self.r = r; self.first = first; self.last = last }
    override var rect: CGRect { r }
    override var writingDirection: NSWritingDirection { .leftToRight }
    override var containsStart: Bool { first }
    override var containsEnd: Bool { last }
    override var isVertical: Bool { false }
}

/// The mark on the cursor where it has two sides: at the edge of text that
/// runs against what's round it. A small flag at the cursor's top, pointing
/// the way typing will run; filled when the writer is holding the side. A
/// tap on it flips the side. It's bigger than it's drawn, to be touched.
final class CalamusSideFlag: UIView {
    static let reach: CGFloat = 13
    var rightToLeft = false { didSet { setNeedsDisplay() } }
    var held = false { didSet { setNeedsDisplay() } }

    override init(frame: CGRect) {
        super.init(frame: frame)
        backgroundColor = .clear
        isOpaque = false
        contentMode = .redraw
        isAccessibilityElement = true
        accessibilityTraits = .button
        accessibilityLabel = "Typing direction"
    }

    required init?(coder: NSCoder) { fatalError() }

    /// Put the flag on a cursor: `caret` in the superview's coordinates.
    func sit(on caret: CGRect) {
        frame = CGRect(
            x: caret.midX - Self.reach, y: caret.minY - Self.reach + 4,
            width: Self.reach * 2, height: Self.reach * 2)
    }

    override func draw(_ rect: CGRect) {
        // The cursor's top is at the middle of the view, a little down.
        let x = bounds.midX, top = bounds.midY - 4
        let out: CGFloat = rightToLeft ? -7 : 7
        let flag = UIBezierPath()
        flag.move(to: CGPoint(x: x, y: top))
        flag.addLine(to: CGPoint(x: x + out, y: top + 3.5))
        flag.addLine(to: CGPoint(x: x, y: top + 7))
        flag.close()
        tintColor.setStroke()
        flag.lineWidth = 1.5
        flag.lineJoinStyle = .round
        if held {
            tintColor.setFill()
            flag.fill()
        }
        flag.stroke()
    }

    override func tintColorDidChange() {
        super.tintColorDidChange()
        setNeedsDisplay()
    }
}

/// Words, sentences and paragraphs as Calamus finds them, so a double tap,
/// option-arrow and the rest go by its rules and not UIKit's. Characters,
/// lines and the document stay with UIKit's own tokenizer, which asks the
/// view.
///
/// UIKit asks with a direction. Looking forward, a position belongs to the
/// unit that starts at it or holds it, and the boundary is a unit's end;
/// looking back, to the unit that ends at it or holds it, and the boundary
/// is a unit's start.
final class CalamusTokenizer: UITextInputStringTokenizer {
    private weak var view: CalamusTextView?

    init(_ view: CalamusTextView) {
        self.view = view
        super.init(textInput: view)
    }

    private func unit(_ granularity: UITextGranularity) -> EditUnit? {
        switch granularity {
        case .word: return .word
        case .sentence: return .sentence
        case .paragraph: return .paragraph
        default: return nil
        }
    }

    private func forward(_ direction: UITextDirection) -> Bool {
        let d = direction.rawValue
        return d == UITextStorageDirection.forward.rawValue
            || d == UITextLayoutDirection.right.rawValue
            || d == UITextLayoutDirection.down.rawValue
    }

    /// The unit `offset` belongs to, looking forward or back.
    private func range(_ offset: Int, _ unit: EditUnit, forward: Bool, in view: CalamusTextView) -> EditRange? {
        if forward { return view.unitRange(at: offset, unit) }
        guard offset > 0 else { return nil }
        return view.unitRange(at: view.clusterBefore(offset), unit)
    }

    override func rangeEnclosingPosition(
        _ position: UITextPosition, with granularity: UITextGranularity, inDirection direction: UITextDirection
    ) -> UITextRange? {
        guard let view, let unit = unit(granularity) else {
            return super.rangeEnclosingPosition(position, with: granularity, inDirection: direction)
        }
        return range(view.offset(position), unit, forward: forward(direction), in: view)
            .map { CalamusRange(Int($0.start), Int($0.end)) }
    }

    override func isPosition(
        _ position: UITextPosition, atBoundary granularity: UITextGranularity, inDirection direction: UITextDirection
    ) -> Bool {
        guard let view, let unit = unit(granularity) else {
            return super.isPosition(position, atBoundary: granularity, inDirection: direction)
        }
        let o = view.offset(position)
        // A paragraph's own ends count as words' too. A tap past the last
        // word (after its full stop, say) puts the cursor there; told it's
        // no boundary, UIKit goes looking for one, into the next paragraph.
        if unit == .word, view.atParagraphEdge(o) { return true }
        if forward(direction) {
            return range(o, unit, forward: false, in: view).map { Int($0.end) == o } ?? false
        }
        return range(o, unit, forward: true, in: view).map { Int($0.start) == o } ?? false
    }

    override func position(
        from position: UITextPosition, toBoundary granularity: UITextGranularity, inDirection direction: UITextDirection
    ) -> UITextPosition? {
        guard let view, let unit = unit(granularity) else {
            return super.position(from: position, toBoundary: granularity, inDirection: direction)
        }
        let o = view.offset(position)
        let to = forward(direction)
            ? view.offset(from: o, by: unit, edge: .end, count: 1)
            : view.offset(from: o, by: unit, edge: .start, count: -1)
        // A unit's end is with the unit; its start is too.
        return to == o ? nil : CalamusPosition(to, upstream: forward(direction))
    }

    override func isPosition(
        _ position: UITextPosition, withinTextUnit granularity: UITextGranularity, inDirection direction: UITextDirection
    ) -> Bool {
        guard let view, let unit = unit(granularity) else {
            return super.isPosition(position, withinTextUnit: granularity, inDirection: direction)
        }
        return range(view.offset(position), unit, forward: forward(direction), in: view) != nil
    }
}

/// Follows a stroke: every point the touch passed through (coalesced, so
/// the Pencil's full rate), with its pressure and time.
final class CalamusInkGesture: UIGestureRecognizer {
    struct Sample { let at: CGPoint; let pressure: Float; let time: TimeInterval }
    private(set) var samples: [Sample] = []
    private var taken = 0
    /// The one touch that draws; any other is ignored, or ends the stroke.
    private var tracked: UITouch?
    /// What drew the stroke: a Pencil, or a finger (with Draw with Finger on).
    private(set) var touchType: UITouch.TouchType?

    /// The samples since the last take.
    func take() -> [Sample] {
        defer { taken = samples.count }
        return Array(samples[taken...])
    }

    private func record(_ touches: Set<UITouch>, _ event: UIEvent) {
        guard let touch = tracked, touches.contains(touch), let view else { return }
        for t in event.coalescedTouches(for: touch) ?? [touch] {
            let pressure: Float = t.type == .pencil && t.maximumPossibleForce > 0
                ? Float(t.force / t.maximumPossibleForce) : 1
            samples.append(Sample(at: t.preciseLocation(in: view), pressure: pressure, time: t.timestamp))
        }
    }

    override func touchesBegan(_ touches: Set<UITouch>, with event: UIEvent) {
        if state == .began || state == .changed {
            // Under the Pencil, another touch is a resting hand: ignored.
            if tracked?.type == .pencil { return }
            // A second finger: it's a pinch or a scroll, not ink. The
            // stroke under way is dropped (each finger had drawn a line).
            state = .cancelled
            return
        }
        guard touches.count == 1, state == .possible, let touch = touches.first else { state = .failed; return }
        tracked = touch
        touchType = touch.type
        samples = []
        taken = 0
        record(touches, event)
        state = .began
    }

    override func touchesMoved(_ touches: Set<UITouch>, with event: UIEvent) {
        guard let tracked, touches.contains(tracked) else { return }
        record(touches, event)
        state = .changed
    }

    override func touchesEnded(_ touches: Set<UITouch>, with event: UIEvent) {
        guard let tracked, touches.contains(tracked) else { return }
        record(touches, event)
        state = .ended
    }

    override func touchesCancelled(_ touches: Set<UITouch>, with event: UIEvent) {
        state = .cancelled
    }

    override func reset() {
        super.reset()
        tracked = nil
    }
}

/// Says no to Scribble (writing into the text with the Pencil): here the
/// Pencil draws ink.
final class CalamusNoScribble: NSObject, UIScribbleInteractionDelegate {
    static let shared = CalamusNoScribble()
    func scribbleInteraction(_ interaction: UIScribbleInteraction, shouldBeginAt location: CGPoint) -> Bool { false }
}

final class CalamusTextView: UIView, UITextInput, UIGestureRecognizerDelegate, PKCanvasViewDelegate {
    static let size: CGFloat = 17
    static let lineHeight: CGFloat = 24
    /// The size its text is set at, and its lines' height: the
    /// typeface's ([`CalamusTypeface`]), or 17 on 24.
    let size: CGFloat
    let lineHeight: CGFloat

    private let editor: CalamusEditor?
    private let fonts: [CTFont]
    /// Bold, italic and bold italic, where the typeface has them.
    private let faceFonts: [CTFont?]
    private var lines: [EditLine] = []
    private var synced: CalamusSynced

    var placeholder = ""
    /// How every paragraph's lines sit across the width: one setting for
    /// the whole text, kept by the host.
    var align: EditAlign = .start {
        didSet { if align != oldValue { change { $0.setAlign(align: align) } } }
    }
    /// How each kind of paragraph is set (a document's).
    /// Room the host draws in, by paragraph (an equation set from its
    /// TeX): each at least that tall.
    var room: [EditRoom] = [] {
        didSet { if room != oldValue { change { $0.setRoom(room: room) } } }
    }
    var preset: EditPreset = .plain {
        didSet { if preset != oldValue { change { $0.setPreset(preset: preset) } } }
    }
    /// When the paragraph being written is set again in full. Whatever's
    /// chosen, a pause in typing sets it in full too.
    var retypeset: EditRetypeset = .everyKey {
        didSet { if retypeset != oldValue { change { $0.setRetypeset(retypeset: retypeset) } } }
    }
    /// Whether the paragraph being written is waiting to be set in full,
    /// and the pause that will set it.
    private var holding = false
    private var pause: Timer?
    static let retypesetPause: TimeInterval = 1.5

    private func waitForPause() {
        holding = editor?.isHolding() ?? false
        pause?.invalidate()
        pause = nil
        guard holding else { return }
        pause = Timer.scheduledTimer(withTimeInterval: Self.retypesetPause, repeats: false) { [weak self] _ in
            MainActor.assumeIsolated { self?.change { $0.retypesetNow() } }
        }
    }
    /// The text changed here (typing, deleting, composing).
    var onTextChange: ((String) -> Void)?
    /// And with it the editor's history, to keep beside the text: the
    /// whole of it, every time, so for a short text.
    var onHistoryChange: ((Data) -> Void)?
    /// Something the history keeps changed: told without the history, for
    /// a host that asks for it when it saves (`CalamusOpened.history`).
    var onEdit: (() -> Void)?

    private func edited(_ editor: CalamusEditor) {
        onEdit?()
        onHistoryChange?(editor.history())
    }
    /// Ink was added or taken off: the strokes, to keep beside the history.
    var onInkChange: ((Data) -> Void)?

    // MARK: Ink

    /// The strokes on the text, where their paragraphs are now.
    private var strokes: [InkStroke] = []
    /// The eraser's trail and the lasso, shown as they're drawn (the pen's
    /// stroke is PencilKit's: `penCanvas`).
    private let liveInk = CAShapeLayer()
    /// The strokes, drawn over the text and into the margin beside it.
    private let inkLayer = CalamusInk.Layer()
    private lazy var inkGesture = CalamusInkGesture(target: self, action: #selector(inked(_:)))

    /// Pencil draws; a finger selects, scrolls and places the cursor. With
    /// Draw with Finger on, a finger draws too (and a trackpad still
    /// selects), except while the text has the cursor: then a finger is the
    /// text's until the text lets go (tapped away, the keyboard put away,
    /// the Pencil picked up). Not changed under a held finger, whose drag
    /// is selecting: it's routed again as it lifts.
    private func routeTouches() {
        guard holdAnchor == nil else { return }
        let finger = CalamusSettings.drawWithFinger.isOn && !isFirstResponder
        let ink: [NSNumber] = finger
            ? [UITouch.TouchType.pencil, .direct].map { NSNumber(value: $0.rawValue) }
            : [NSNumber(value: UITouch.TouchType.pencil.rawValue)]
        let text: [NSNumber] = (finger ? [UITouch.TouchType.indirectPointer] : [.direct, .indirectPointer])
            .map { NSNumber(value: $0.rawValue) }
        inkGesture.allowedTouchTypes = ink
        penCanvas.drawingPolicy = finger ? .anyInput : .pencilOnly
        // PencilKit's drawing recognizer is the text's (setUpPen), and
        // draws: it takes what the ink does.
        let drawing = penCanvas.drawingGestureRecognizer
        drawing.allowedTouchTypes = ink
        fingerHold.allowedTouchTypes = [NSNumber(value: UITouch.TouchType.direct.rawValue)]
        fingerHold.isEnabled = finger
        if !finger { settleTaps() }
        for g in gestureRecognizers ?? [] where g !== inkGesture && g !== drawing && g !== fingerHold { g.allowedTouchTypes = text }
    }

    @objc private func inked(_ g: CalamusInkGesture) {
        if g.state == .began {
            fingerDrawing = g.touchType == .direct
            tool = CalamusPen.tool
            // Picking up the pen puts the keyboard away, and brings the
            // host's pen menu.
            if isFirstResponder { resignFirstResponder() }
            CalamusPen.picked?()
        }
        switch tool {
        case .pen: pen(g)
        case .eraser, .strokeEraser: erase(g)
        case .lasso: lasso(g)
        }
    }

    /// The tool the touch began with.
    private var tool: CalamusInkTool = .pen

    /// The pen's stroke is PencilKit's (`penCanvas`): drawn as it's drawn
    /// with the platform's own ink, and kept as it was drawn. All this
    /// gesture does for it is let go of the picked ink as the pen comes
    /// down, and drop the stroke when a second finger does.
    private func pen(_ g: CalamusInkGesture) {
        switch g.state {
        case .began: clearInkSelection()
        case .cancelled, .failed: cancelPen()
        default: break
        }
    }

    // MARK: The pen (PencilKit)

    /// PencilKit's canvas, over what of the text (and the margin beside it)
    /// is on screen: as big as that and no bigger, since PencilKit draws
    /// into one GPU surface its size, and a long text's is past what the
    /// GPU can make (a magenta flash where the ink should be). It takes
    /// no touches itself: its drawing recognizer is the text's, on while
    /// the pen is the tool (`preparePen`).
    private let penCanvas = PKCanvasView()
    /// A stroke is under way: the canvas stays put till it's done.
    private var penDrawing = false
    /// The canvas is being cleared: not a stroke to keep.
    private var clearingPen = false
    /// The tool PencilKit was last given, as colour and width.
    private var penTool: (UInt32, Double)?
    private var scrollWatch: NSKeyValueObservation?

    private func setUpPen() {
        penCanvas.backgroundColor = .clear
        penCanvas.isOpaque = false
        penCanvas.isScrollEnabled = false
        // PencilKit shifts colours for dark mode by its own rule; the
        // host's (`CalamusStyle.inkShown`) is applied to the colour it's
        // handed, so the stroke being drawn and the stroke kept match.
        penCanvas.overrideUserInterfaceStyle = .light
        penCanvas.delegate = self
        insertSubview(penCanvas, at: 0)
        // The canvas takes no touches. It lies over the text, so a finger
        // on it would be the canvas's, not the text's (no cursor moved, no
        // selection), and PencilKit makes its canvas take the keyboard a
        // moment after any touch on it. Its drawing recognizer is the
        // text's instead, and takes only what draws (`routeTouches`).
        penCanvas.isUserInteractionEnabled = false
        addGestureRecognizer(penCanvas.drawingGestureRecognizer)
        // The ink gesture runs beside PencilKit's: it puts the keyboard
        // away, brings the host's pen menu, and drops a stroke a second
        // finger cancels.
        inkGesture.delegate = self
    }

    /// The pen in hand gets PencilKit, in the pen's colour and width.
    /// Asked as a touch is hit-tested, before it lands.
    private func preparePen() {
        let drawing = CalamusPen.tool == .pen
        let g = penCanvas.drawingGestureRecognizer
        if g.view !== self { addGestureRecognizer(g) }
        // Not mid-stroke: turning it off would drop the stroke.
        if g.isEnabled != drawing, !penDrawing { g.isEnabled = drawing }
        guard drawing else { return }
        let want = (CalamusStyle.inkShown(CalamusStyle.ink), CalamusStyle.inkWidth)
        guard penTool.map({ $0 != want }) ?? true else { return }
        penTool = want
        penCanvas.tool = PKInkingTool(.monoline, color: UIColor(cgColor: CalamusInk.color(want.0)), width: want.1)
    }

    /// The pen's canvas over what's on screen of the text and its margin,
    /// and a margin round that.
    private func fitPen() {
        guard !penDrawing else { return }
        let area = bounds.insetBy(dx: -CalamusStyle.inkMargin, dy: 0)
        var seen = area
        if let scroll = enclosingScroll {
            seen = scroll.convert(scroll.bounds, to: self).insetBy(dx: -160, dy: -160).intersection(area)
        } else if let window {
            seen = window.convert(window.bounds, to: self).insetBy(dx: -160, dy: -160).intersection(area)
        }
        if seen.isNull || seen.isEmpty { seen = CGRect(x: 0, y: 0, width: 1, height: 1) }
        let frame = seen.integral
        if penCanvas.frame != frame { penCanvas.frame = frame }
    }

    private var enclosingScroll: UIScrollView? {
        var v = superview
        while let s = v { if let scroll = s as? UIScrollView { return scroll }; v = s.superview }
        return nil
    }

    override func didMoveToWindow() {
        super.didMoveToWindow()
        if window == nil { settleTaps() }
        scrollWatch = enclosingScroll?.observe(\.contentOffset, options: [.new]) { [weak self] _, _ in
            MainActor.assumeIsolated { self?.fitPen() }
        }
        fitPen()
    }

    /// A second finger came down: the stroke under way is dropped.
    private func cancelPen() {
        let g = penCanvas.drawingGestureRecognizer
        g.isEnabled = false
        g.isEnabled = true
    }

    func canvasViewDidBeginUsingTool(_ canvasView: PKCanvasView) {
        penDrawing = true
    }

    func canvasViewDidEndUsingTool(_ canvasView: PKCanvasView) {
        // Moved on the next turn of the run loop: the stroke just finished
        // may not have been handed over yet, and it's placed by where the
        // canvas was when it was drawn.
        DispatchQueue.main.async { [weak self] in
            guard let self else { return }
            self.penDrawing = false
            self.fitPen()
        }
    }

    /// A stroke finished: it goes on the text as PencilKit drew it, at the
    /// width PencilKit drew it (`CalamusPencil`: not the pen's width, nor
    /// its points' size), and PencilKit lets go of it in the same
    /// frame, so nothing blinks or changes as the pen lifts.
    func canvasViewDrawingDidChange(_ canvasView: PKCanvasView) {
        guard !clearingPen, !canvasView.drawing.strokes.isEmpty else { return }
        var added = false
        if let editor {
            for s in canvasView.drawing.strokes {
                let (points, width) = penStroke(s)
                if fingerDrawing, Self.isTap(points) {
                    fingerTapped(points, width: width)
                    continue
                }
                if !points.isEmpty, editor.addStroke(points: points, width: width, color: CalamusStyle.ink) != nil { added = true }
            }
        }
        if added {
            hasInk = true
            reload()
        }
        clearingPen = true
        canvasView.drawing = PKDrawing()
        clearingPen = false
        if added { inkChanged() }
    }

    /// A PencilKit stroke in the text's points, and how wide it was drawn.
    private func penStroke(_ s: PKStroke) -> ([InkPoint], Double) {
        let corner = penCanvas.frame.origin
        let points = s.path.interpolatedPoints(by: .distance(1.5)).map { p -> InkPoint in
            let at = p.location.applying(s.transform)
            return InkPoint(x: at.x + corner.x, y: at.y + corner.y,
                            pressure: Float(min(max(p.force, 0), 1)), time: Float(p.timeOffset))
        }
        return (points, CalamusPencil.drawnWidth(of: s))
    }

    // MARK: A finger that draws, back to the text

    // With Draw with Finger on, a finger draws, and goes to the text when
    // what it does can't be ink: held still (the cursor, then a drag
    // selects), tapped twice in one spot on words with no ink near (the
    // word), or tapped three times or more, fast, over text (the cursor:
    // someone trying to get there). A tap's dot waits `tapWindow` before
    // it's kept, so taps that turn out to be the text's leave nothing in
    // the text's history.

    /// The stroke under way was drawn with a finger.
    private var fingerDrawing = false
    private lazy var fingerHold = UILongPressGestureRecognizer(target: self, action: #selector(fingerHeld(_:)))
    /// Where a held finger first put the cursor: a drag selects from it.
    private var holdAnchor: UITextPosition?
    /// The finger's recent taps, drawn but not yet kept.
    private var fingerTaps: [(at: CGPoint, points: [InkPoint], width: Double)] = []
    /// Those taps' dots, shown while they wait.
    private let tapDots = CAShapeLayer()
    private var tapsTimer: Timer?

    /// How long a finger holds still to go to the text, and how still.
    static let holdFor: TimeInterval = 0.5
    static let holdStill: CGFloat = 6
    /// Taps closer together than this in time are one run of taps.
    static let tapWindow: TimeInterval = 0.4
    /// A tap: a stroke this small, this quick.
    static let tapSize: CGFloat = 8
    static let tapTime: Float = 0.3
    /// Two taps this close are in one spot; no ink this near, for a word.
    static let tapSpot: CGFloat = 12
    static let inkNear: CGFloat = 30
    /// Angry taps land this close to the first.
    static let angrySpread: CGFloat = 30

    static func isTap(_ points: [InkPoint]) -> Bool {
        guard let first = points.first else { return false }
        let xs = points.map(\.x), ys = points.map(\.y)
        let size = max((xs.max() ?? 0) - (xs.min() ?? 0), (ys.max() ?? 0) - (ys.min() ?? 0))
        return CGFloat(size) < tapSize && (points.last?.time ?? 0) - first.time < tapTime
    }

    @objc private func fingerHeld(_ g: UILongPressGestureRecognizer) {
        let at = g.location(in: self)
        switch g.state {
        case .began:
            // The dot the finger started is dropped.
            cancelPen()
            settleTaps(keep: false)
            guard let p = closestPosition(to: at) else { return }
            // First: taking the keyboard routes touches, not under this hold.
            holdAnchor = p
            _ = becomeFirstResponder()
            selectedTextRange = textRange(from: p, to: p)
        case .changed:
            guard let a = holdAnchor, let p = closestPosition(to: at) else { return }
            selectedTextRange = compare(a, to: p) == .orderedDescending ? textRange(from: p, to: a) : textRange(from: a, to: p)
        default:
            holdAnchor = nil
            routeTouches()
        }
    }

    /// On a line of words, not in the margin or past a line's end.
    private func overText(_ point: CGPoint) -> Bool {
        guard let p = closestPosition(to: point) else { return false }
        let caret = caretRect(for: p)
        return abs(point.y - caret.midY) <= caret.height / 2 + 4 && abs(point.x - caret.minX) <= max(caret.height, 16)
    }

    private func fingerTapped(_ points: [InkPoint], width: Double) {
        let at = CGPoint(x: CGFloat(points.map(\.x).reduce(0, +)) / CGFloat(points.count),
                         y: CGFloat(points.map(\.y).reduce(0, +)) / CGFloat(points.count))
        fingerTaps.append((at, points, width))
        let spots = fingerTaps.map(\.at)
        let first = spots[0]
        if spots.count >= 3, overText(at), spots.allSatisfy({ hypot($0.x - first.x, $0.y - first.y) < Self.angrySpread }),
           !Self.isRow(spots) {
            settleTaps(keep: false)
            toText(at, word: false)
            return
        }
        if spots.count == 2, overText(at), hypot(at.x - first.x, at.y - first.y) < Self.tapSpot,
           CalamusInkCut.hit(strokes, at: at, reach: Self.inkNear) == nil {
            settleTaps(keep: false)
            toText(at, word: true)
            return
        }
        showTapDots()
        tapsTimer?.invalidate()
        tapsTimer = Timer.scheduledTimer(withTimeInterval: Self.tapWindow, repeats: false) { [weak self] _ in
            MainActor.assumeIsolated { self?.settleTaps() }
        }
    }

    /// Dots marching one way along a line, evenly spaced: an ellipsis,
    /// not angry taps (which land in a jumble, however they happen to fall).
    static func isRow(_ spots: [CGPoint]) -> Bool {
        let steps = zip(spots, spots.dropFirst()).map { (dx: $1.x - $0.x, dy: $1.y - $0.y) }
        let oneWay = steps.allSatisfy { $0.dx > 4 } || steps.allSatisfy { $0.dx < -4 }
        let level = steps.allSatisfy { abs($0.dy) < 4 }
        let widths = steps.map { abs($0.dx) }
        let even = (widths.max() ?? 0) <= 2 * (widths.min() ?? 0)
        return oneWay && level && even
    }

    private func toText(_ at: CGPoint, word: Bool) {
        clearInkSelection()
        guard let p = closestPosition(to: at) else { return }
        _ = becomeFirstResponder()
        var range = textRange(from: p, to: p)
        if word, let editor {
            let at = UInt32(offset(p))
            if let w = editor.unitRangeAt(offset: at, unit: .word),
               let start = position(from: beginningOfDocument, offset: Int(w.start)),
               let end = position(from: beginningOfDocument, offset: Int(w.end)) {
                range = textRange(from: start, to: end)
            }
        }
        selectedTextRange = range
    }

    private func showTapDots() {
        let path = CGMutablePath()
        for tap in fingerTaps {
            guard let first = tap.points.first else { continue }
            path.move(to: CGPoint(x: CGFloat(first.x), y: CGFloat(first.y)))
            for p in tap.points { path.addLine(to: CGPoint(x: CGFloat(p.x), y: CGFloat(p.y))) }
        }
        tapDots.strokeColor = CalamusInk.color(CalamusStyle.inkShown(CalamusStyle.ink))
        tapDots.lineWidth = fingerTaps.last.map { CGFloat($0.width) } ?? CGFloat(CalamusStyle.inkWidth)
        tapDots.path = path
    }

    /// The waiting taps kept as ink (or, not `keep`, dropped).
    private func settleTaps(keep: Bool = true) {
        tapsTimer?.invalidate()
        tapsTimer = nil
        let taps = fingerTaps
        fingerTaps = []
        tapDots.path = nil
        guard keep, !taps.isEmpty, let editor else { return }
        var added = false
        for tap in taps where editor.addStroke(points: tap.points, width: tap.width, color: CalamusStyle.ink) != nil { added = true }
        guard added else { return }
        hasInk = true
        reload()
        inkChanged()
    }

    // MARK: Erasers

    /// Where the eraser has been, for its trail.
    private var erasing: [CGPoint] = []
    /// What the pass has left of each stroke it reached, by id: shown while
    /// the pen is down, and written to the text once, when it lifts. Writing
    /// on every move rewrote a stroke once per touch event, and each
    /// rewrite stays in the text's history.
    private var erasedLeft: [UInt64: [InkStroke]] = [:]

    private func erase(_ g: CalamusInkGesture) {
        switch g.state {
        case .began:
            clearInkSelection()
            erasing = []
            erasedLeft = [:]
            fallthrough
        case .changed:
            let fresh = g.take().map(\.at)
            guard !fresh.isEmpty else { return }
            let stretch = (erasing.last.map { [$0] } ?? []) + fresh
            erasing += fresh
            if eraseAlong(stretch) { inkLayer.strokes = shownInk() }
            showEraser()
        case .ended:
            let fresh = g.take().map(\.at)
            if !fresh.isEmpty { _ = eraseAlong((erasing.last.map { [$0] } ?? []) + fresh) }
            fallthrough
        default:
            // A cancelled wipe (a second finger came down) erases nothing.
            if g.state == .cancelled {
                erasedLeft = [:]
                inkLayer.strokes = shownInk()
            }
            writeErased()
            erasing = []
            liveInk.path = nil
            liveInk.lineDashPattern = nil
        }
    }

    /// Erase along a stretch of the path, in what the pass shows; whether
    /// anything changed.
    private func eraseAlong(_ path: [CGPoint]) -> Bool {
        guard !path.isEmpty else { return false }
        let whole: Bool
        let radius: CGFloat
        switch tool {
        case .eraser(let width): (whole, radius) = (false, max(width, 2) / 2)
        default: (whole, radius) = (true, 3)
        }
        // A stroke can be drawn in pieces (an underline across lines); its
        // pieces share an id and go together.
        var byId: [UInt64: [InkStroke]] = [:]
        for s in strokes { byId[s.id, default: []].append(s) }
        var changed = false
        for (id, drawn) in byId {
            let pieces = erasedLeft[id] ?? drawn
            guard pieces.contains(where: { CalamusInkCut.touches($0.points, width: $0.width, path: path, radius: radius) }) else { continue }
            if whole {
                erasedLeft[id] = []
                changed = true
                continue
            }
            // Only the pieces the eraser reaches change; a near miss leaves
            // the stroke as it was.
            var left: [InkStroke] = []
            var cut = false
            for piece in pieces {
                guard let runs = CalamusInkCut.cut(piece.points, width: piece.width, path: path, radius: radius) else {
                    left.append(piece)
                    continue
                }
                cut = true
                left += runs.map { var s = piece; s.points = $0; return s }
            }
            if cut {
                erasedLeft[id] = left
                changed = true
            }
        }
        return changed
    }

    /// The strokes, with what the eraser pass has left in place of those it reached.
    private func shownInk() -> [InkStroke] {
        guard !erasedLeft.isEmpty else { return strokes }
        var out = strokes.filter { erasedLeft[$0.id] == nil }
        // Not a stroke taken off meanwhile (an undo, a sync).
        let ids = Set(strokes.map(\.id))
        for (id, left) in erasedLeft where ids.contains(id) { out += left }
        return out
    }

    /// Write the pass to the text: one undo, and per stroke it reached, one
    /// removal and its pieces.
    private func writeErased() {
        let left = erasedLeft
        erasedLeft = [:]
        guard let editor, !left.isEmpty else { return }
        editor.beginStep(code: "ink.erase")
        for (id, pieces) in left {
            guard editor.removeStroke(id: id) else { continue }
            for piece in pieces {
                _ = editor.addStroke(points: piece.points, width: piece.width, color: piece.color)
            }
        }
        editor.endStep()
        hasInk = true
        reload()
        inkChanged()
    }

    private func showEraser() {
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        defer { CATransaction.commit() }
        liveInk.lineDashPattern = nil
        switch tool {
        case .eraser(let width):
            guard let p = erasing.last else { return }
            let r = max(width, 2) / 2
            liveInk.strokeColor = UIColor.secondaryLabel.cgColor
            liveInk.lineWidth = 1
            liveInk.path = CGPath(ellipseIn: CGRect(x: p.x - r, y: p.y - r, width: r * 2, height: r * 2), transform: nil)
        default:
            // The stroke eraser's trail.
            let path = CGMutablePath()
            path.addLines(between: Array(erasing.suffix(40)))
            liveInk.strokeColor = UIColor.secondaryLabel.withAlphaComponent(0.45).cgColor
            liveInk.lineWidth = 6
            liveInk.path = path
        }
    }

    // MARK: Lasso

    /// The strokes the lasso holds, by id, and where it was.
    private var inkSelection: Set<UInt64> = []
    private var lassoPath: [CGPoint] = []
    private var lassoAt: CGPoint?
    private let selectionBox = CAShapeLayer()
    private lazy var inkMenu = CalamusInkMenu(self)

    private func lasso(_ g: CalamusInkGesture) {
        switch g.state {
        case .began:
            clearInkSelection()
            lassoPath = []
            fallthrough
        case .changed:
            lassoPath += g.take().map(\.at)
            CATransaction.begin()
            CATransaction.setDisableActions(true)
            let path = CGMutablePath()
            if let f = lassoPath.first { path.move(to: f); path.addLines(between: lassoPath); path.closeSubpath() }
            liveInk.strokeColor = tintColor.cgColor
            liveInk.lineWidth = 1.5
            liveInk.lineDashPattern = [5, 4]
            liveInk.path = path
            CATransaction.commit()
        case .ended:
            lassoPath += g.take().map(\.at)
            let lasso = lassoPath
            if lasso.count > 2 {
                inkSelection = Set(strokes.filter { CalamusInkCut.lassoed($0.points, by: lasso) }.map(\.id))
                let box = lasso.dropFirst().reduce(CGRect(origin: lasso[0], size: .zero)) { $0.union(CGRect(origin: $1, size: .zero)) }
                lassoAt = CGPoint(x: box.midX, y: box.midY)
                CalamusPen.lassoUsed? { [weak self] clips in self?.pasteInk(clips) }
                showInkSelection()
            }
            fallthrough
        default:
            lassoPath = []
            liveInk.path = nil
            liveInk.lineDashPattern = nil
        }
    }

    private var selectedStrokes: [InkStroke] { strokes.filter { inkSelection.contains($0.id) } }

    /// The box round the picked strokes, where it's drawn: drag inside it
    /// to move them, by a corner to resize them.
    private var inkBox: CGRect? {
        CalamusInkCut.bounds(selectedStrokes.flatMap(\.points))?.insetBy(dx: -8, dy: -8)
    }

    private func showInkSelection(menu: Bool = true) {
        guard let box = inkBox else { drawInkBox(nil); return }
        drawInkBox(box)
        if menu { inkMenu.show(at: CGPoint(x: box.midX, y: box.minY), around: box) }
    }

    /// The box and its corner handles.
    private func drawInkBox(_ box: CGRect?) {
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        defer { CATransaction.commit() }
        if selectionBox.superlayer == nil {
            selectionBox.fillColor = tintColor.withAlphaComponent(0.05).cgColor
            selectionBox.strokeColor = tintColor.cgColor
            selectionBox.lineWidth = 1.5
            selectionBox.lineDashPattern = [6, 4]
            layer.addSublayer(selectionBox)
            handles.fillColor = UIColor.systemBackground.cgColor
            handles.strokeColor = tintColor.cgColor
            handles.lineWidth = 1.5
            layer.addSublayer(handles)
        }
        guard let box else {
            selectionBox.path = nil
            handles.path = nil
            return
        }
        selectionBox.path = CGPath(roundedRect: box, cornerWidth: 6, cornerHeight: 6, transform: nil)
        let dots = CGMutablePath()
        for c in Self.corners(of: box) {
            dots.addEllipse(in: CGRect(x: c.x - 5, y: c.y - 5, width: 10, height: 10))
        }
        handles.path = dots
    }

    private let handles = CAShapeLayer()

    private static func corners(of box: CGRect) -> [CGPoint] {
        [CGPoint(x: box.minX, y: box.minY), CGPoint(x: box.maxX, y: box.minY),
         CGPoint(x: box.minX, y: box.maxY), CGPoint(x: box.maxX, y: box.maxY)]
    }

    func clearInkSelection() {
        inkSelection = []
        drawInkBox(nil)
    }

    // MARK: Moving and resizing picked ink

    private lazy var inkDrag = UIPanGestureRecognizer(target: self, action: #selector(dragInk(_:)))
    /// What a drag on picked ink is doing: moving it, or resizing it by the
    /// corner (index into `corners(of:)`) it took hold of.
    private enum InkHold { case move, corner(Int) }
    private var inkHold: InkHold?
    private var dragBox: CGRect = .null
    /// Where the finger came down for a drag: the drag goes from there, not
    /// from where the pan was recognized, so the ink stays under the finger.
    private var dragFrom: CGPoint?
    /// How far from a corner a finger still takes hold of it.
    static let handleReach: CGFloat = 22

    /// Where a touch takes hold of the picked ink, if it does.
    private func holdAt(_ p: CGPoint) -> InkHold? {
        guard let box = inkBox else { return nil }
        if let i = Self.corners(of: box).firstIndex(where: { hypot($0.x - p.x, $0.y - p.y) <= Self.handleReach }) {
            return .corner(i)
        }
        return box.contains(p) ? .move : nil
    }

    /// The picked strokes' points as the drag has them now.
    private func dragged(_ g: UIPanGestureRecognizer) -> (CGAffineTransform, CGRect) {
        let now = g.location(in: self)
        let from = dragFrom ?? now
        let t = CGPoint(x: now.x - from.x, y: now.y - from.y)
        switch inkHold {
        case .corner(let i):
            let corners = Self.corners(of: dragBox)
            let fixed = corners[3 - i], held = corners[i]
            let moved = CGPoint(x: held.x + t.x, y: held.y + t.y)
            let sx = max(0.1, (moved.x - fixed.x) / (held.x - fixed.x))
            let sy = max(0.1, (moved.y - fixed.y) / (held.y - fixed.y))
            let m = CGAffineTransform(translationX: fixed.x, y: fixed.y).scaledBy(x: sx, y: sy).translatedBy(x: -fixed.x, y: -fixed.y)
            return (m, dragBox.applying(m))
        default:
            let m = CGAffineTransform(translationX: t.x, y: t.y)
            return (m, dragBox.applying(m))
        }
    }

    private static func moved(_ s: InkStroke, by m: CGAffineTransform) -> InkStroke {
        var out = s
        out.points = s.points.map { p in
            let q = CGPoint(x: p.x, y: p.y).applying(m)
            return InkPoint(x: q.x, y: q.y, pressure: p.pressure, time: p.time)
        }
        return out
    }

    @objc private func dragInk(_ g: UIPanGestureRecognizer) {
        switch g.state {
        case .began:
            dragBox = inkBox ?? .null
            UIMenuController.shared.hideMenu()
        case .changed:
            let (m, box) = dragged(g)
            // The picked strokes follow the finger; the rest stay.
            inkLayer.strokes = strokes.map { inkSelection.contains($0.id) ? Self.moved($0, by: m) : $0 }
            drawInkBox(box)
        case .ended:
            let (m, _) = dragged(g)
            placeInk(m)
            inkHold = nil
        default:
            inkHold = nil
            reload()
            showInkSelection(menu: false)
        }
    }

    /// Puts the picked strokes where the drag left them, as one step: each
    /// is read again where it is now, so an underline dragged under other
    /// words underlines those.
    private func placeInk(_ m: CGAffineTransform) {
        guard let editor, !m.isIdentity else { reload(); showInkSelection(menu: false); return }
        let picked = selectedStrokes
        editor.beginStep(code: "ink.move")
        for id in Set(picked.map(\.id)) { _ = editor.removeStroke(id: id) }
        var placed: Set<UInt64> = []
        for s in picked {
            let s = Self.moved(s, by: m)
            if let id = editor.addStroke(points: s.points, width: s.width, color: s.color) { placed.insert(id) }
        }
        editor.endStep()
        hasInk = true
        reload()
        inkChanged()
        inkSelection = placed
        showInkSelection(menu: false)
    }

    func deleteInk() {
        guard let editor, !inkSelection.isEmpty else { return }
        editor.beginStep(code: "ink.erase")
        for id in inkSelection { _ = editor.removeStroke(id: id) }
        editor.endStep()
        clearInkSelection()
        hasInk = true
        reload()
        inkChanged()
    }

    /// Paste strokes where the lasso was, keeping their shape.
    func pasteInk(_ clips: [CalamusInkClip]) {
        guard let editor, let box = CalamusInkCut.bounds(clips.flatMap(\.points)) else { return }
        let at = lassoAt ?? CGPoint(x: box.midX, y: box.midY)
        let dx = at.x - box.midX + 12, dy = at.y - box.midY + 12
        var added: Set<UInt64> = []
        editor.beginStep(code: "ink.paste")
        for c in clips {
            let pts = c.points.map { InkPoint(x: $0.x + dx, y: $0.y + dy, pressure: $0.pressure, time: $0.time) }
            if let id = editor.addStroke(points: pts, width: c.width, color: c.color) { added.insert(id) }
        }
        editor.endStep()
        guard !added.isEmpty else { return }
        lassoAt = CGPoint(x: at.x + 12, y: at.y + 12)
        hasInk = true
        reload()
        inkChanged()
        inkSelection = added
        showInkSelection()
    }

    /// Whether this block has had ink: then every change to the text saves
    /// the ink again in the format kept beside the history, for a build
    /// that still reads it there. (The history holds the strokes now.)
    private var hasInk = false

    private func keepInk() {
        guard hasInk, let editor else { return }
        onInkChange?(editor.ink())
    }

    /// Ink went on or off: the history holds it, so it's kept again too.
    private func inkChanged() {
        guard let editor else { return }
        edited(editor)
        keepInk()
    }

    /// Takes the last stroke off, as a step of its own (Undo does this too).
    func removeLastStroke() {
        guard let editor, let last = strokes.last, editor.removeStroke(id: last.id) else { return }
        reload()
        hasInk = true
        inkChanged()
    }

    // MARK: Undo: one history for typing and ink

    private lazy var undoer = CalamusUndo(self)
    override var undoManager: UndoManager? { undoer }

    var canUndoStep: Bool { editor?.canUndo() ?? false }
    var canRedoStep: Bool { editor?.canRedo() ?? false }
    var undoStepName: String { CalamusUndo.name(editor?.undoCode()) }

    func undoStep() { applyHistory { $0.undo() } }
    func redoStep() { applyHistory { $0.redo() } }

    /// An undo or a redo: it may change the text, the ink, or both.
    private func applyHistory(_ body: (CalamusEditor) -> Bool) {
        guard let editor else { return }
        clearInkSelection()
        var did = false
        change { did = body($0) }
        guard did else { return }
        if !editor.strokes().isEmpty { hasInk = true }
        inkChanged()
        reportBlocks()
    }
    // MARK: A document

    /// Whether the text is a whole document: paragraphs with kinds.
    private var isDocument = false
    /// Told the paragraphs as set, and which the cursor's in, whenever
    /// either changes.
    var onBlocksChange: (([EditBlock], Int?) -> Void)?
    private var reported: ([EditBlock], Int?, [EditEmbed]) = ([], nil, [])

    private func reportBlocks() {
        guard isDocument, let editor else { return }
        let blocks = documentSections(editor.blocks()) { editor.textIn(range: $0).allSatisfy(\.isWhitespace) }
        let at = editor.selection().start
        let current = isFirstResponder ? blocks.firstIndex { $0.range.start <= at && at <= $0.range.end } : nil
        // An object's inside can change with no paragraph changing (a
        // table's new row): that's news too.
        let embeds = editor.embeds()
        guard blocks != reported.0 || current != reported.1 || embeds != reported.2 else { return }
        reported = (blocks, current, embeds)
        // Not during a view update: this lands in SwiftUI state.
        DispatchQueue.main.async { [weak self] in self?.onBlocksChange?(blocks, current) }
    }

    /// A change to the document that may leave its text alone (a kind):
    /// the history's told of it either way.
    private func changeDocument(_ body: (CalamusEditor) -> Void) {
        guard let editor else { return }
        let before = editor.text()
        change(body)
        if editor.text() == before { edited(editor); keepInk() }
        reportBlocks()
    }

    /// Make the paragraph at `offset` a kind, or with none, every
    /// paragraph the selection touches.
    func setKind(_ kind: EditKind, at offset: Int?) {
        changeDocument { editor in
            if let offset {
                editor.setKindAt(offset: UInt32(offset), kind: kind)
            } else {
                editor.setKind(kind: kind)
            }
        }
    }

    func moveBlock(_ block: EditBlock, before: UInt32?) {
        changeDocument { $0.moveBlocks(range: block.range, before: before) }
    }

    /// Replace the paragraphs in `range` (their text, breaks between them
    /// and all) with `text`, and put the caret at its end.
    func replaceBlocks(_ range: EditRange, with text: String) {
        changeDocument { editor in
            editor.replace(range: range, text: text)
        }
        focusDocument(at: Int(range.start) + text.utf16.count)
    }

    func removeBlock(_ block: EditBlock) {
        changeDocument { editor in
            // With its break; the document's first keeps the opening one.
            let only = editor.blocks().count == 1
            let start = only ? block.range.start : block.range.start - 1
            if block.range.start == 1, !only {
                editor.replace(range: EditRange(start: 1, end: block.range.end + 1), text: "")
            } else {
                editor.replace(range: EditRange(start: start, end: block.range.end), text: "")
            }
        }
    }

    // MARK: Objects set as blocks (mamre#54)

    /// Every object shown, in the order of the text.
    func embeds() -> [EditEmbed] {
        editor?.embeds() ?? []
    }

    /// A new object as a paragraph after the cursor's: `caption` its text,
    /// `fields` (an `id` among them) pinned to its break.
    @discardableResult
    func insertEmbed(caption: String, fields: [String: String]) -> Bool {
        var done = false
        changeDocument { editor in
            done = editor.insertEmbed(caption: caption, fields: fields.map { EditField(key: $0.key, value: $0.value) })
        }
        return done
    }

    func setEmbedField(_ id: String, _ key: String, _ value: String) {
        changeDocument { _ = $0.setEmbedField(id: id, key: key, value: value) }
    }

    func embedListInsert(_ id: String, _ list: String, at index: Int, _ value: String) {
        changeDocument { _ = $0.embedListInsert(id: id, list: list, index: UInt32(index), value: value) }
    }

    func embedListRemove(_ id: String, _ list: String, at index: Int) {
        changeDocument { _ = $0.embedListRemove(id: id, list: list, index: UInt32(index)) }
    }

    func embedListMove(_ id: String, _ list: String, from: Int, to: Int) {
        changeDocument { _ = $0.embedListMove(id: id, list: list, from: UInt32(from), to: UInt32(to)) }
    }

    /// A new paragraph after the one the cursor's in.
    func addParagraph(_ text: String, kind: EditKind) {
        changeDocument { editor in
            let at = editor.selection().end
            let end = editor.blocks().first { $0.range.start <= at && at <= $0.range.end }?.range.end ?? editor.length()
            editor.replace(range: EditRange(start: end, end: end), text: "\n" + text)
            editor.setKindAt(offset: end + 1, kind: kind)
        }
    }

    // MARK: Finding

    /// Told how many matches there are of what's being looked for, and
    /// which is selected, whenever either changes.
    var onFindChange: ((_ count: Int, _ current: Int?) -> Void)?
    private var reportedFind: (count: Int, current: Int?) = (0, nil)

    /// Look for `term` (blank stops looking): the first match from the
    /// selection on is selected and scrolled into view.
    func find(_ term: String) {
        moveSelection { _ = $0.setFind(term: term) }
        revealFound()
    }

    /// Select the next match, or the one before, and scroll it into view.
    func findStep(forward: Bool) {
        moveSelection { _ = $0.findStep(forward: forward) }
        revealFound()
    }

    private func moveSelection(_ body: (CalamusEditor) -> Void) {
        guard let editor else { return }
        inputDelegate?.selectionWillChange(self)
        body(editor)
        inputDelegate?.selectionDidChange(self)
        selectionChanged()
        setNeedsDisplay()
    }

    private func reportFound() {
        let now = CalamusFound.state(editor)
        guard now != reportedFind else { return }
        reportedFind = now
        // Not during a view update: this lands in SwiftUI state.
        DispatchQueue.main.async { [weak self] in self?.onFindChange?(now.count, now.current) }
    }

    /// Scroll whatever holds the text so the selected match shows.
    private func revealFound() {
        guard let editor, let box = CalamusFound.currentBox(editor, lineHeight: lineHeight) else { return }
        var holder = superview
        while let view = holder, !(view is UIScrollView) { holder = view.superview }
        guard let scroll = holder as? UIScrollView else { return }
        let target = convert(box, to: scroll)
        let shown = scroll.bounds.inset(by: scroll.adjustedContentInset)
        guard !shown.contains(target) else { return }
        // Into the middle, as far as the content goes.
        let inset = scroll.adjustedContentInset
        let lowest = -inset.top
        let highest = max(lowest, scroll.contentSize.height + inset.bottom - scroll.bounds.height)
        let y = min(max(target.midY - inset.top - shown.height / 2, lowest), highest)
        scroll.setContentOffset(CGPoint(x: scroll.contentOffset.x, y: y), animated: true)
    }

    /// Take the keyboard with the cursor at `offset`.
    func focusDocument(at offset: Int) {
        becomeFirstResponder()
        placeCaret(offset)
    }

    /// Return, when someone's listening: the text is cut at the cursor and
    /// they're handed what's kept and what came after it (a new paragraph).
    var onReturn: ((_ head: String, _ tail: String) -> Void)?
    /// Backspace at the very start. Say true to have taken it (joined this
    /// paragraph to the one before, say).
    var onJoin: (() -> Bool)?

    /// Put the cursor at a UTF-16 offset.
    func placeCaret(_ offset: Int) {
        guard let editor else { return }
        let at = UInt32(max(0, min(offset, Int(editor.length()))))
        editor.setSelection(range: EditRange(start: at, end: at))
        inputDelegate?.selectionWillChange(self)
        reload()
        selectionChanged()
        inputDelegate?.selectionDidChange(self)
    }

    /// Cut the text at the cursor for `onReturn`. False if nobody's
    /// listening or an input method is mid-word.
    private func breakParagraph() -> Bool {
        guard let editor, let onReturn, editor.marked() == nil else { return false }
        let s = editor.selection()
        let tail = editor.textIn(range: EditRange(start: s.end, end: editor.length()))
        change { $0.replace(range: EditRange(start: s.start, end: editor.length()), text: "") }
        onReturn(editor.text(), tail)
        return true
    }

    /// Backspace at the start of the text, offered to `onJoin`.
    private func joinBefore() -> Bool {
        guard let editor, let onJoin, editor.marked() == nil else { return false }
        let s = editor.selection()
        return s.start == 0 && s.end == 0 && onJoin()
    }

    var onFocusChange: ((Bool) -> Void)?

    private let sideFlag = CalamusSideFlag()
    /// Whether the keyboard up now types right to left, once it's said.
    private var keyboardRightToLeft: Bool?
    /// The shortcut bar's button that flips the cursor's side.
    private lazy var flipButton = UIBarButtonItem(
        image: UIImage(systemName: "arrow.left.arrow.right"), style: .plain,
        target: self, action: #selector(flipSide))

    weak var inputDelegate: (any UITextInputDelegate)?
    var markedTextStyle: [NSAttributedString.Key: Any]?
    lazy var tokenizer: any UITextInputTokenizer = CalamusTokenizer(self)

    /// A view of `text`, taken up from `history` if there's one kept: the
    /// text as it was left, with what the text alone can't say. `writer`
    /// is this device's person.
    convenience init(text: String, history: Data? = nil, ink: Data? = nil, writer: String = "calamus", document: Bool = false, kinds: [EditKind] = [], typeface: CalamusTypeface = CalamusTypeface()) {
        self.init(opened: CalamusOpened(text: text, history: history, ink: ink, writer: writer, document: document, kinds: kinds, typeface: typeface))
    }

    /// A view of a text opened already (off the main thread, say).
    init(opened: CalamusOpened) {
        let typeface = opened.typeface
        let (size, lineHeight) = (typeface.size, typeface.lineHeight)
        self.size = size
        self.lineHeight = lineHeight
        fonts = opened.loaded.map { CTFontCreateWithFontDescriptor($0.descriptor, size, nil) }
        faceFonts = opened.faces.fonts(size: size)
        editor = opened.editor
        synced = CalamusSynced(opened.text)
        super.init(frame: .zero)
        isDocument = opened.document && editor != nil
        hasInk = opened.hasInk
        backgroundColor = .clear
        isOpaque = false
        contentMode = .redraw
        liveInk.fillColor = nil
        liveInk.lineCap = .round
        liveInk.lineJoin = .round
        layer.addSublayer(inkLayer.layer)
        layer.addSublayer(liveInk)
        tapDots.fillColor = nil
        tapDots.lineCap = .round
        layer.addSublayer(tapDots)
        fingerHold.minimumPressDuration = Self.holdFor
        fingerHold.allowableMovement = Self.holdStill
        fingerHold.delegate = self
        addGestureRecognizer(fingerHold)
        // The Pencil draws here, so it doesn't also write (Scribble).
        addInteraction(UIScribbleInteraction(delegate: CalamusNoScribble.shared))
        let interaction = UITextInteraction(for: .editable)
        interaction.textInput = self
        addInteraction(interaction)
        // UITextInteraction places the cursor only once the view is first
        // responder; a tap before that has to make it so.
        focusTap.delegate = self
        addGestureRecognizer(focusTap)
        // A tap on a stroke picks it, before the text sees the tap.
        inkTap.delegate = self
        addGestureRecognizer(inkTap)
        focusTap.require(toFail: inkTap)
        // A double tap on ink selects the word beneath it, as on any text;
        // a single tap waits to see it isn't one.
        inkDoubleTap.numberOfTapsRequired = 2
        inkDoubleTap.delegate = self
        addGestureRecognizer(inkDoubleTap)
        inkTap.require(toFail: inkDoubleTap)
        // Picked ink is dragged to move it, by a corner to resize it.
        inkDrag.maximumNumberOfTouches = 1
        inkDrag.delegate = self
        addGestureRecognizer(inkDrag)
        registerForTraitChanges([UITraitUserInterfaceStyle.self]) { (view: CalamusTextView, _) in
            view.setNeedsDisplay()
            view.inkLayer.redraw()
        }
        addGestureRecognizer(inkGesture)
        setUpPen()
        routeTouches()
        sideFlag.isHidden = true
        sideFlag.addGestureRecognizer(UITapGestureRecognizer(target: self, action: #selector(flipSide)))
        addSubview(sideFlag)
        flipButton.accessibilityLabel = "Flip typing direction"
        flipButton.isEnabled = false
        // Held down, the button offers the other way of working.
        flipButton.menu = staysPutMenu()
        editor?.setStaysPut(on: Self.staysPut)
        NotificationCenter.default.addObserver(
            self, selector: #selector(staysPutChanged), name: UserDefaults.didChangeNotification, object: nil)
        inputAssistantItem.trailingBarButtonGroups.append(
            UIBarButtonItemGroup(barButtonItems: [flipButton], representativeItem: nil))
        NotificationCenter.default.addObserver(
            self, selector: #selector(keyboardChanged),
            name: UITextInputMode.currentInputModeDidChangeNotification, object: nil)
        reload()
    }

    /// The keyboard's language changed. At the edge of text that runs the
    /// other way from what's round it, the cursor goes to the side the
    /// new keyboard types on: where its letters will show.
    @objc private func keyboardChanged() {
        guard isFirstResponder, let editor, let language = textInputMode?.primaryLanguage else { return }
        let rightToLeft = NSLocale.characterDirection(forLanguage: language) == .rightToLeft
        keyboardRightToLeft = rightToLeft
        inputDelegate?.selectionWillChange(self)
        _ = editor.face(rightToLeft: rightToLeft)
        inputDelegate?.selectionDidChange(self)
        // Moved or not, the flag has something new to say.
        selectionChanged()
    }

    required init?(coder: NSCoder) { fatalError() }

    // MARK: From outside

    /// The text as it is here.
    var text: String { editor?.text() ?? synced.text }

    /// Take text from outside (the block changed somewhere else). Text this
    /// view already has, or already reported, changes nothing.
    func sync(_ text: String) {
        guard synced.isNews(text) else { return }
        guard let editor, editor.text() != text else { return }
        inputDelegate?.textWillChange(self)
        editor.setText(text: text)
        inputDelegate?.textDidChange(self)
        reload()
        selectionChanged()
        keepInk()
    }

    /// How tall the text is set `width` wide.
    func height(forWidth width: CGFloat) -> CGFloat {
        guard let editor else { return lineHeight }
        editor.setWidth(width: Double(width))
        return max(CGFloat(editor.height()), inkBottom)
    }

    /// How far down the ink goes, and a generous line more: the view is
    /// at least this tall, so ink drawn below the last line is still on
    /// the page and can be picked, and there's always room to write under
    /// the lowest stroke.
    private var inkBottom: CGFloat {
        let bottom = strokes.flatMap(\.points).map { CGFloat($0.y) }.max()
        return bottom.map { $0 + max(Self.inkReach, lineHeight * Self.roomBelowInk) } ?? 0
    }

    /// The room left under the lowest stroke, in lines.
    static let roomBelowInk: CGFloat = 1.5

    override var intrinsicContentSize: CGSize {
        CGSize(width: UIView.noIntrinsicMetric, height: max(CGFloat(editor?.height() ?? Double(lineHeight)), inkBottom))
    }

    override func layoutSubviews() {
        super.layoutSubviews()
        editor?.setWidth(width: Double(bounds.width))
        inkLayer.fit(bounds, scale: traitCollection.displayScale)
        fitPen()
        reload()
        // Set at its own width, the paragraphs may sit somewhere else.
        reportBlocks()
    }

    /// Ink can start in the margin beside the text (a bar beside some
    /// lines), so the view takes touches a little past its sides.
    override func point(inside point: CGPoint, with event: UIEvent?) -> Bool {
        preparePen()
        if bounds.insetBy(dx: -CalamusStyle.inkMargin, dy: 0).contains(point) { return true }
        // Ink drawn past the text (an underline under its last line, say)
        // still takes a touch on it, and picked ink's box and handles do.
        if let box = inkBox, box.insetBy(dx: -Self.handleReach, dy: -Self.handleReach).contains(point) { return true }
        return CalamusInkCut.hit(strokes, at: point, reach: Self.inkReach) != nil
    }

    // MARK: Focus

    /// A tap on ink takes neither the keyboard nor the cursor.
    override var canBecomeFirstResponder: Bool { editor != nil && !tapOnInk }

    @discardableResult
    override func becomeFirstResponder() -> Bool {
        let became = super.becomeFirstResponder()
        if became {
            onFocusChange?(true)
            if let language = textInputMode?.primaryLanguage {
                keyboardRightToLeft = NSLocale.characterDirection(forLanguage: language) == .rightToLeft
            }
            selectionChanged()
            setNeedsDisplay()
            routeTouches()
        }
        return became
    }

    @discardableResult
    override func resignFirstResponder() -> Bool {
        let resigned = super.resignFirstResponder()
        if resigned {
            // A run of typing ends when the text lets go of the keyboard.
            editor?.endStep()
            onFocusChange?(false)
            showSide()
            setNeedsDisplay()
            routeTouches()
        }
        return resigned
    }

    @objc private func focus(_ tap: UITapGestureRecognizer) {
        guard !isFirstResponder else { return }
        if let p = closestPosition(to: tap.location(in: self)) {
            selectedTextRange = textRange(from: p, to: p)
        }
        becomeFirstResponder()
    }

    private lazy var focusTap = UITapGestureRecognizer(target: self, action: #selector(focus(_:)))
    private lazy var inkTap = UITapGestureRecognizer(target: self, action: #selector(pickInk(_:)))
    private lazy var inkDoubleTap = UITapGestureRecognizer(target: self, action: #selector(wordUnderInk(_:)))

    /// A double tap on ink: the word beneath is selected, as if the ink
    /// weren't there.
    @objc private func wordUnderInk(_ tap: UITapGestureRecognizer) {
        tapOnInk = false
        clearInkSelection()
        selectWord(at: tap.location(in: self))
    }

    /// The word at `point` selected, and the keyboard brought up.
    private func selectWord(at point: CGPoint) {
        guard let editor, let p = closestPosition(to: point) else { return }
        becomeFirstResponder()
        let at = UInt32(offset(p))
        let word = editor.unitRangeAt(offset: at, unit: .word) ?? EditRange(start: at, end: at)
        inputDelegate?.selectionWillChange(self)
        editor.setSelection(range: word)
        reload()
        selectionChanged()
        inputDelegate?.selectionDidChange(self)
    }

    /// How far from a stroke a finger's tap still lands on it.
    static let inkReach: CGFloat = 10

    /// A touch came down on ink: until its tap's settled, the text's own
    /// taps (UITextInteraction's, which can't be told to wait) leave the
    /// cursor and the keyboard be.
    private var tapOnInk = false

    func gestureRecognizer(_ g: UIGestureRecognizer, shouldReceive touch: UITouch) -> Bool {
        if g === inkDrag { dragFrom = touch.location(in: self) }
        if g === inkTap {
            tapOnInk = CalamusInkCut.hit(strokes, at: touch.location(in: self), reach: Self.inkReach) != nil
            // Only as long as a tap takes: held longer, it's the text's
            // (a long press selects what's beneath the ink).
            if tapOnInk {
                DispatchQueue.main.asyncAfter(deadline: .now() + 0.35) { [weak self] in self?.tapOnInk = false }
            }
        }
        return true
    }

    /// A tap on a stroke: it alone is picked, to move, resize or delete.
    @objc private func pickInk(_ tap: UITapGestureRecognizer) {
        DispatchQueue.main.async { [weak self] in self?.tapOnInk = false }
        guard let id = CalamusInkCut.hit(strokes, at: tap.location(in: self), reach: Self.inkReach) else { return }
        inkSelection = [id]
        lassoAt = nil
        showInkSelection()
    }

    /// Once focused, taps belong to UITextInteraction. A tap on ink is the
    /// ink's; one anywhere else lets go of picked ink.
    override func gestureRecognizerShouldBegin(_ g: UIGestureRecognizer) -> Bool {
        if g === inkTap {
            let p = g.location(in: self)
            let onInk = CalamusInkCut.hit(strokes, at: p, reach: Self.inkReach) != nil
            if !onInk, !inkSelection.isEmpty, holdAt(p) == nil { clearInkSelection() }
            return onInk
        }
        if g === inkDoubleTap {
            return CalamusInkCut.hit(strokes, at: g.location(in: self), reach: Self.inkReach) != nil
        }
        if g === inkDrag {
            // Where the drag started, not where it's got to.
            inkHold = holdAt(dragFrom ?? g.location(in: self))
            return inkHold != nil
        }
        if g === focusTap { return !isFirstResponder }
        return super.gestureRecognizerShouldBegin(g)
    }

    /// The text's taps wait to see whether a tap was on ink.
    /// The text's single taps wait to see whether a tap was on ink (a
    /// long press over ink is the text's); scrolling and the text's own
    /// drags wait to see whether a drag took hold of picked ink.
    func gestureRecognizer(_ g: UIGestureRecognizer, shouldBeRequiredToFailBy other: UIGestureRecognizer) -> Bool {
        if g === inkTap {
            return other.view === self && other !== inkGesture && other !== inkDoubleTap
                && (other as? UITapGestureRecognizer)?.numberOfTapsRequired == 1
        }
        if g === inkDrag {
            return other is UIPanGestureRecognizer && other !== inkGesture
        }
        return false
    }

    func gestureRecognizer(_ g: UIGestureRecognizer, shouldRecognizeSimultaneouslyWith other: UIGestureRecognizer) -> Bool {
        // A drag on picked ink is the ink's alone.
        g !== inkDrag && other !== inkDrag
    }

    /// The system's cursor and selection drawing, which UITextInteraction
    /// brings along.
    private var selectionDisplay: UITextSelectionDisplayInteraction? {
        interactions.lazy.compactMap { $0 as? UITextSelectionDisplayInteraction }.first
    }

    /// Whether the cursor stays where the writer put it at the edge of
    /// text that runs the other way: the same for every text block, and
    /// kept. A setting (`CalamusSettings.cursorStaysPut`), off unless the
    /// writer turns it on, here or in settings.
    static var staysPut: Bool {
        get { CalamusSettings.cursorStaysPut.isOn }
        set { CalamusSettings.cursorStaysPut.isOn = newValue }
    }

    private func staysPutMenu() -> UIMenu {
        UIMenu(children: [
            UIDeferredMenuElement.uncached { done in
                let action = UIAction(
                    title: CalamusSettings.cursorStaysPut.title,
                    subtitle: "Typing never jumps to the other end of a phrase. You step out yourself.",
                    state: Self.staysPut ? .on : .off
                ) { _ in Self.staysPut.toggle() }
                done([action])
            }
        ])
    }

    /// Settings change on any thread (CoreML registers its defaults off
    /// the main one as a model loads): handled on the main one.
    @objc nonisolated private func staysPutChanged() {
        if Thread.isMainThread {
            MainActor.assumeIsolated { settingsChanged() }
        } else {
            DispatchQueue.main.async { [weak self] in self?.settingsChanged() }
        }
    }

    private func settingsChanged() {
        // Any setting may have changed: Draw with Finger decides who draws.
        routeTouches()
        guard let editor, editor.staysPut() != Self.staysPut else { return }
        editor.setStaysPut(on: Self.staysPut)
        sideChanged()
    }

    /// Put the cursor on its other side and hold it there: the flag's tap
    /// and the shortcut bar's button.
    @objc private func flipSide() {
        guard let editor else { return }
        inputDelegate?.selectionWillChange(self)
        let flipped = editor.flipSide()
        inputDelegate?.selectionDidChange(self)
        if flipped { selectionChanged() }
    }

    /// Show the flag where the cursor has two sides, and nowhere else.
    private func showSide() {
        guard let editor, isFirstResponder else {
            sideFlag.isHidden = true
            flipButton.isEnabled = false
            return
        }
        let side = editor.caretSide()
        flipButton.isEnabled = side.choice
        // The flag shows where the cursor has two sides, and where the
        // keyboard runs against the text the cursor's in: English about
        // to be typed into Hebrew, before the first letter says so.
        let selection = editor.selection()
        let typing = keyboardRightToLeft ?? side.rightToLeft
        let against = typing != side.rightToLeft && selection.start == selection.end
        sideFlag.isHidden = !(side.choice || against)
        guard side.choice || against else { return }
        // With a choice it shows the side; with none, the way the next
        // letter will run.
        sideFlag.rightToLeft = side.choice ? side.rightToLeft : typing
        sideFlag.held = side.held
        sideFlag.sit(on: cg(editor.caretRect(at: editor.caret())))
    }

    /// The selection moved or the side changed: the flag, and the box
    /// round what typing's kept in, which is drawn with the text.
    private func sideChanged() {
        showSide()
        setNeedsDisplay()
    }

    /// Tell the system the selection moved, so it redraws the cursor.
    private func selectionChanged() {
        // The cursor left a paragraph that was waiting: it's set in full.
        if holding, editor?.isHolding() == false { reload() }
        reportBlocks()
        reportFound()
        sideChanged()
        guard let display = selectionDisplay else { return }
        if isFirstResponder && !display.isActivated { display.isActivated = true }
        display.setNeedsSelectionUpdate()
    }

    /// Where UIKit draws the cursor, selection and handles.
    var textInputView: UIView { self }

    // MARK: Changes

    private func reload() {
        let before = (lines.last.map { $0.top + $0.height }, inkBottom)
        lines = editor?.lines() ?? []
        waitForPause()
        strokes = editor?.strokes() ?? []
        inkLayer.strokes = shownInk()
        if before != (lines.last.map({ $0.top + $0.height }), inkBottom) { invalidateIntrinsicContentSize() }
        showSide()
        setNeedsDisplay()
        reportFound()
    }

    /// Wraps every change to the text made here: tells the input delegate
    /// before and after, as UIKit requires, then whoever's listening.
    ///
    /// Not of the keyboard's own changes (`byKeyboard`): it made them. Told
    /// of each letter as if the text had changed under it, it lost track of
    /// the word being typed, and a correction that came late went in over
    /// the words after it.
    private func change(byKeyboard: Bool = false, _ body: (CalamusEditor) -> Void) {
        guard let editor else { return }
        if !byKeyboard { inputDelegate?.textWillChange(self) }
        body(editor)
        if !byKeyboard { inputDelegate?.textDidChange(self) }
        reload()
        selectionChanged()
        let now = editor.text()
        if now != synced.text {
            synced.report(now)
            onTextChange?(now)
            edited(editor)
            keepInk()
        }
    }

    fileprivate func offset(_ p: UITextPosition) -> Int { (p as? CalamusPosition)?.offset ?? 0 }

    private func place(_ p: UITextPosition) -> EditPlace {
        let upstream = (p as? CalamusPosition)?.upstream ?? false
        return EditPlace(offset: UInt32(max(0, offset(p))), affinity: upstream ? .upstream : .downstream)
    }

    // For the tokenizer.

    fileprivate func unitRange(at offset: Int, _ unit: EditUnit) -> EditRange? {
        editor?.unitRangeAt(offset: UInt32(max(0, offset)), unit: unit)
    }

    fileprivate func offset(from offset: Int, by unit: EditUnit, edge: EditEdge, count: Int32) -> Int {
        guard let editor else { return offset }
        return Int(editor.offsetByUnits(offset: UInt32(max(0, offset)), unit: unit, edge: edge, count: count))
    }

    fileprivate func clusterBefore(_ offset: Int) -> Int {
        guard let editor else { return offset }
        return Int(editor.offsetByClusters(offset: UInt32(max(0, offset)), count: -1))
    }

    /// Whether `offset` is where a paragraph (a line of the text) starts or
    /// ends.
    fileprivate func atParagraphEdge(_ offset: Int) -> Bool {
        let length = Int(editor?.length() ?? 0)
        guard offset > 0, offset < length else { return true }
        return text(in: CalamusRange(offset - 1, offset + 1))?.contains("\n") ?? false
    }

    private func editRange(_ r: UITextRange) -> EditRange {
        let a = offset(r.start), b = offset(r.end)
        return EditRange(start: UInt32(max(0, min(a, b))), end: UInt32(max(0, max(a, b))))
    }

    private func cg(_ r: EditRect) -> CGRect {
        CGRect(x: r.x, y: r.y, width: r.width, height: r.height)
    }

    // MARK: Drawing

    override func draw(_ rect: CGRect) {
        guard let ctx = UIGraphicsGetCurrentContext(), let editor else { return }
        if editor.length() == 0, !placeholder.isEmpty {
            let font = UIFont.systemFont(ofSize: size)
            let y = (lineHeight - font.lineHeight) / 2
            (placeholder as NSString).draw(
                at: CGPoint(x: 0, y: y),
                withAttributes: [.font: font, .foregroundColor: UIColor(CalamusStyle.placeholder)])
            return
        }
        // What's being looked for, behind the text.
        CalamusFound.draw(editor, found: UIColor(CalamusStyle.found).cgColor,
                          current: UIColor(CalamusStyle.foundCurrent).cgColor, in: ctx)
        // Marked text: tinted, as the system does.
        if let marked = editor.marked() {
            ctx.setFillColor(tintColor.withAlphaComponent(0.15).cgColor)
            for r in editor.selectionRects(range: marked) { ctx.fill(cg(r)) }
        }
        // The stretch that typing is being kept in: a faint box, so English
        // going into Hebrew is seen to.
        if isFirstResponder {
            let boxes = editor.keptInRects().map { cg($0).insetBy(dx: -1.5, dy: 2) }
            ctx.setFillColor(tintColor.withAlphaComponent(0.10).cgColor)
            ctx.setStrokeColor(tintColor.withAlphaComponent(0.45).cgColor)
            ctx.setLineWidth(1)
            for box in boxes {
                let path = UIBezierPath(roundedRect: box, cornerRadius: 3).cgPath
                ctx.addPath(path)
                ctx.fillPath()
                ctx.addPath(path)
                ctx.strokePath()
            }
        }
        let text = UIColor(CalamusStyle.text)
        CalamusInline.draw(
            lines, fonts: fonts, faces: faceFonts, size: size,
            selection: isFirstResponder ? editor.selection() : nil,
            colors: CalamusInlineColors(
                text: text.cgColor,
                faint: text.withAlphaComponent(0.28).cgColor,
                marker: text.withAlphaComponent(0.55).cgColor,
                link: tintColor.cgColor),
            in: ctx)
        // Ink is on its own layer, over this one (`inkLayer`).
    }

    // MARK: UIKeyInput

    var hasText: Bool { (editor?.length() ?? 0) > 0 }

    func insertText(_ text: String) {
        if text == "\n", breakParagraph() { return }
        change(byKeyboard: true) { editor in
            editor.replace(range: editor.marked() ?? editor.selection(), text: text)
        }
    }

    // MARK: Bold, italic, links: Command-B, I and K, and the edit menu

    /// Command-B, and Bold in the edit menu: `**` round the selection, or
    /// off it.
    override func toggleBoldface(_ sender: Any?) { toggle(.strong) }

    /// Command-I, and Italic in the edit menu.
    override func toggleItalics(_ sender: Any?) { toggle(.emphasis) }

    /// Command-K: the selection made a link's text, the cursor left where
    /// its url goes.
    @objc func addLink() { toggle(.link) }

    override var keyCommands: [UIKeyCommand]? {
        let link = UIKeyCommand(title: "Link", action: #selector(addLink), input: "k", modifierFlags: .command)
        link.discoverabilityTitle = "Add Link"
        return (super.keyCommands ?? []) + [link]
    }

    private func toggle(_ mark: EditMark) {
        inputDelegate?.selectionWillChange(self)
        change { $0.toggleMark(mark: mark) }
        inputDelegate?.selectionDidChange(self)
    }

    /// The link at the selection, if it's in one.
    private var linkHere: URL? {
        guard let editor else { return nil }
        return editor.linkAt(at: editor.selection().start).flatMap(CalamusInline.url)
    }

    /// The edit menu: the system's, and Open Link when the cursor's in one.
    func editMenu(for textRange: UITextRange, suggestedActions: [UIMenuElement]) -> UIMenu? {
        guard let url = linkHere else { return UIMenu(children: suggestedActions) }
        let open = UIAction(title: "Open Link", image: UIImage(systemName: "safari")) { _ in
            UIApplication.shared.open(url)
        }
        return UIMenu(children: [open] + suggestedActions)
    }

    // MARK: Cut, Copy, Paste: what the edit menu and Command-X, C and V do

    override func canPerformAction(_ action: Selector, withSender sender: Any?) -> Bool {
        guard let editor else { return false }
        let s = editor.selection()
        switch action {
        case #selector(UIResponderStandardEditActions.copy(_:)), #selector(UIResponderStandardEditActions.cut(_:)):
            return s.start != s.end
        case #selector(UIResponderStandardEditActions.paste(_:)):
            return UIPasteboard.general.hasStrings
        case #selector(UIResponderStandardEditActions.selectAll(_:)):
            return editor.length() > 0 && !(s.start == 0 && s.end == editor.length())
        case #selector(UIResponderStandardEditActions.toggleBoldface(_:)),
             #selector(UIResponderStandardEditActions.toggleItalics(_:)),
             #selector(addLink):
            return true
        case #selector(UIResponderStandardEditActions.toggleUnderline(_:)):
            return false
        default:
            return super.canPerformAction(action, withSender: sender)
        }
    }

    /// The selected text, on the pasteboard.
    override func copy(_ sender: Any?) {
        guard let editor else { return }
        let s = editor.selection()
        guard s.start != s.end else { return }
        UIPasteboard.general.string = editor.textIn(range: s)
    }

    override func cut(_ sender: Any?) {
        guard let editor else { return }
        let s = editor.selection()
        guard s.start != s.end else { return }
        UIPasteboard.general.string = editor.textIn(range: s)
        inputDelegate?.selectionWillChange(self)
        change { $0.replace(range: s, text: "") }
        inputDelegate?.selectionDidChange(self)
    }

    /// The pasteboard's text, in place of the selection: a step of its own.
    override func paste(_ sender: Any?) {
        guard let text = UIPasteboard.general.string, !text.isEmpty, let editor else { return }
        // A paste is a step of its own, not part of the typing round it.
        editor.endStep()
        inputDelegate?.selectionWillChange(self)
        change { editor in
            editor.replace(range: editor.marked() ?? editor.selection(), text: text)
        }
        inputDelegate?.selectionDidChange(self)
        editor.endStep()
        reportBlocks()
    }

    override func selectAll(_ sender: Any?) {
        guard let editor else { return }
        inputDelegate?.selectionWillChange(self)
        editor.setSelection(range: EditRange(start: 0, end: editor.length()))
        reload()
        selectionChanged()
        inputDelegate?.selectionDidChange(self)
    }

    func deleteBackward() {
        // Picked ink goes before any text does.
        if !inkSelection.isEmpty { return deleteInk() }
        if joinBefore() { return }
        change(byKeyboard: true) { $0.deleteBackward() }
    }

    // MARK: UITextInput: text and ranges

    func text(in range: UITextRange) -> String? {
        editor?.textIn(range: editRange(range))
    }

    func replace(_ range: UITextRange, withText text: String) {
        change(byKeyboard: true) { $0.replace(range: editRange(range), text: text) }
    }

    var selectedTextRange: UITextRange? {
        get {
            guard let editor else { return nil }
            let s = editor.selection()
            // Where the cursor is, it's been put: handed back, it stays.
            return CalamusRange(
                Int(s.start), Int(s.end), upstream: editor.caret().affinity == .upstream, settled: true)
        }
        set {
            guard let newValue, let editor, !tapOnInk else { return }
            inputDelegate?.selectionWillChange(self)
            if newValue.isEmpty {
                editor.setCaret(at: place(newValue.start))
                // A touch on a spot two places share takes the side the
                // keyboard types on.
                let chosen = (newValue.start as? CalamusPosition)?.settled ?? false
                if !chosen, let keyboardRightToLeft {
                    _ = editor.settle(rightToLeft: keyboardRightToLeft)
                }
            } else {
                editor.setSelection(range: editRange(newValue))
            }
            inputDelegate?.selectionDidChange(self)
            selectionChanged()
        }
    }

    var markedTextRange: UITextRange? {
        guard let m = editor?.marked() else { return nil }
        return CalamusRange(Int(m.start), Int(m.end))
    }

    func setMarkedText(_ markedText: String?, selectedRange: NSRange) {
        change { editor in
            let selected = EditRange(
                start: UInt32(max(0, selectedRange.location)),
                end: UInt32(max(0, selectedRange.location + selectedRange.length)))
            editor.setMarkedText(text: markedText ?? "", selected: selected)
        }
    }

    func unmarkText() {
        change { $0.unmarkText() }
    }

    var beginningOfDocument: UITextPosition { CalamusPosition(0) }
    var endOfDocument: UITextPosition { CalamusPosition(Int(editor?.length() ?? 0)) }

    func textRange(from fromPosition: UITextPosition, to toPosition: UITextPosition) -> UITextRange? {
        CalamusRange(
            offset(fromPosition), offset(toPosition),
            upstream: place(fromPosition).affinity == .upstream || place(toPosition).affinity == .upstream,
            settled: (fromPosition as? CalamusPosition)?.settled ?? false)
    }

    func position(from position: UITextPosition, offset delta: Int) -> UITextPosition? {
        if delta == 0 { return position }
        let o = offset(position) + delta
        guard o >= 0, o <= Int(editor?.length() ?? 0) else { return nil }
        return CalamusPosition(o)
    }

    func position(from position: UITextPosition, in direction: UITextLayoutDirection, offset delta: Int) -> UITextPosition? {
        guard let editor else { return nil }
        switch direction {
        case .left, .right:
            // Across the page, whichever way the text there runs.
            let right = (direction == .right) == (delta >= 0)
            var at = place(position)
            for _ in 0..<abs(delta) {
                guard let next = editor.placeBeside(at: at, right: right) else { break }
                at = next
            }
            // An arrow chooses its side by stepping to it.
            return CalamusPosition(at, settled: true)
        case .up: return editor.placeByLines(at: place(position), lines: Int32(-delta), goalX: nil).map { CalamusPosition($0) }
        case .down: return editor.placeByLines(at: place(position), lines: Int32(delta), goalX: nil).map { CalamusPosition($0) }
        @unknown default: return nil
        }
    }

    func compare(_ position: UITextPosition, to other: UITextPosition) -> ComparisonResult {
        let a = offset(position), b = offset(other)
        return a < b ? .orderedAscending : a > b ? .orderedDescending : .orderedSame
    }

    func offset(from: UITextPosition, to toPosition: UITextPosition) -> Int {
        offset(toPosition) - offset(from)
    }

    func position(within range: UITextRange, farthestIn direction: UITextLayoutDirection) -> UITextPosition? {
        switch direction {
        case .left, .up: return range.start
        default: return range.end
        }
    }

    func characterRange(byExtending position: UITextPosition, in direction: UITextLayoutDirection) -> UITextRange? {
        guard let other = self.position(from: position, in: direction, offset: 1) else { return nil }
        return CalamusRange(offset(position), offset(other))
    }

    func baseWritingDirection(for position: UITextPosition, in direction: UITextStorageDirection) -> NSWritingDirection { .leftToRight }
    func setBaseWritingDirection(_ writingDirection: NSWritingDirection, for range: UITextRange) {}

    // MARK: The thumb's cursor (the keyboard as a trackpad)

    /// How much further the cursor goes than the thumb does.
    static let floatGain: CGFloat = 1.25
    /// Where the thumb began, and where the cursor was then.
    private var floatFrom: (thumb: CGPoint, caret: CGRect)?
    /// The cursor under the thumb: it glides, and lands on a letter only
    /// when let go. (The system's steps a letter at a time.)
    private let floatingCaret = CALayer()
    /// Faintly, where it would land.
    private let landingCaret = CALayer()

    func beginFloatingCursor(at point: CGPoint) {
        guard let range = selectedTextRange else { return }
        let caret = caretRect(for: range.end)
        floatFrom = (point, caret)
        for (l, alpha) in [(landingCaret, 0.3), (floatingCaret, 1.0)] {
            l.backgroundColor = tintColor.withAlphaComponent(alpha).cgColor
            l.cornerRadius = 1
            if l.superlayer == nil { layer.addSublayer(l) }
        }
        selectionDisplay?.cursorView.isHidden = true
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        floatingCaret.frame = caret
        landingCaret.frame = caret
        CATransaction.commit()
    }

    func updateFloatingCursor(at point: CGPoint) {
        guard let from = floatFrom else { return }
        let to = floatTarget(point, from)
        CATransaction.begin()
        // Linear, a frame or so behind: smooth, not stepped.
        CATransaction.setAnimationDuration(0.05)
        CATransaction.setAnimationTimingFunction(CAMediaTimingFunction(name: .linear))
        floatingCaret.frame = CGRect(x: to.x - 1, y: to.y - from.caret.height / 2, width: 2, height: from.caret.height)
        CATransaction.commit()
        if let p = closestPosition(to: to) {
            CATransaction.begin()
            CATransaction.setDisableActions(true)
            landingCaret.frame = caretRect(for: p)
            CATransaction.commit()
        }
    }

    func endFloatingCursor() {
        defer {
            floatFrom = nil
            floatingCaret.removeFromSuperlayer()
            landingCaret.removeFromSuperlayer()
            selectionDisplay?.cursorView.isHidden = false
        }
        guard floatFrom != nil else { return }
        let at = CGPoint(x: floatingCaret.frame.midX, y: floatingCaret.frame.midY)
        if let p = closestPosition(to: at) {
            selectedTextRange = textRange(from: p, to: p)
        }
    }

    /// Where the thumb's put the cursor: its travel, a little further,
    /// kept on the text.
    private func floatTarget(_ thumb: CGPoint, _ from: (thumb: CGPoint, caret: CGRect)) -> CGPoint {
        let x = from.caret.midX + (thumb.x - from.thumb.x) * Self.floatGain
        let y = from.caret.midY + (thumb.y - from.thumb.y) * Self.floatGain
        return CGPoint(x: min(max(x, bounds.minX), bounds.maxX), y: min(max(y, bounds.minY), bounds.maxY))
    }

    // MARK: UITextInput: geometry

    func firstRect(for range: UITextRange) -> CGRect {
        let rects = editor?.selectionRects(range: editRange(range)) ?? []
        return rects.first.map(cg) ?? caretRect(for: range.start)
    }

    func caretRect(for position: UITextPosition) -> CGRect {
        guard let editor else { return .zero }
        return cg(editor.caretRect(at: place(position)))
    }

    func selectionRects(for range: UITextRange) -> [UITextSelectionRect] {
        let rects = editor?.selectionRects(range: editRange(range)) ?? []
        return rects.enumerated().map { i, r in
            CalamusSelectionRect(cg(r), first: i == 0, last: i == rects.count - 1)
        }
    }

    func closestPosition(to point: CGPoint) -> UITextPosition? {
        guard let editor else { return nil }
        return CalamusPosition(editor.closestPlace(x: point.x, y: point.y))
    }

    func closestPosition(to point: CGPoint, within range: UITextRange) -> UITextPosition? {
        guard let p = closestPosition(to: point) else { return nil }
        let r = editRange(range)
        let o = offset(p)
        return o >= Int(r.start) && o <= Int(r.end) ? p : CalamusPosition(min(max(o, Int(r.start)), Int(r.end)))
    }

    func characterRange(at point: CGPoint) -> UITextRange? {
        guard let p = closestPosition(to: point) else { return nil }
        return characterRange(byExtending: p, in: .right)
    }
}

/// A Calamus text view in SwiftUI. `text` is the block's text both ways;
/// `editing` says whether it has the keyboard; setting `focus` gives it the
/// keyboard once.
/// A Calamus editor as a SwiftUI view.
public struct CalamusField: UIViewRepresentable {
    @Binding var text: String
    @Binding var editing: Bool
    @Binding var focus: Bool
    var placeholder = ""
    /// Where to read the block's kept history, to take the text up from
    /// (asked once, when the view's made); and somewhere to hand each new
    /// one.
    var history: (() -> Data?)?
    var writer = "calamus"
    var onHistory: ((Data) -> Void)?
    /// The text opened already (off the main thread, say): then `text`'s
    /// first value, `history`, `ink`, `writer`, `kinds` and `typeface`
    /// aren't read; they were the opening's.
    var opened: CalamusOpened?
    /// Told when something the history keeps changes, without it: ask
    /// `opened` for the history when it's time to keep it.
    var onEdit: (() -> Void)?
    /// Where to read the block's kept ink (asked once, when the view's
    /// made), and somewhere to hand it each time a stroke goes on or off.
    var ink: (() -> Data?)?
    var onInk: ((Data) -> Void)?
    /// The font its text is set in, and the size: read when the view's
    /// made.
    var typeface = CalamusTypeface()
    /// Where to put the cursor when `focus` gives it the keyboard.
    var caret: Int?
    var onReturn: ((_ head: String, _ tail: String) -> Void)?
    var onJoin: (() -> Bool)?
    /// A whole document: one text of paragraphs with kinds. `kinds` are
    /// its paragraphs' when there's no history to say; `handle` is told
    /// the paragraphs as set and takes the page's requests.
    var document = false
    var kinds: [EditKind] = []
    var handle: DocumentHandle?
    /// How the lines sit across the width, the whole text's.
    var align: EditAlign = .start
    /// How each kind of paragraph is set, and when the one being written
    /// is set again in full.
    var preset: EditPreset = .plain
    var retypeset: EditRetypeset = .everyKey

    public init(
        text: Binding<String>, editing: Binding<Bool>, focus: Binding<Bool>, placeholder: String = "",
        history: (() -> Data?)? = nil, writer: String = "calamus", onHistory: ((Data) -> Void)? = nil,
        caret: Int? = nil, onReturn: ((_ head: String, _ tail: String) -> Void)? = nil, onJoin: (() -> Bool)? = nil,
        document: Bool = false, kinds: [EditKind] = [], handle: DocumentHandle? = nil, align: EditAlign = .start,
        preset: EditPreset = .plain, retypeset: EditRetypeset = .everyKey,
        ink: (() -> Data?)? = nil, onInk: ((Data) -> Void)? = nil, typeface: CalamusTypeface = CalamusTypeface(),
        opened: CalamusOpened? = nil, onEdit: (() -> Void)? = nil
    ) {
        _text = text
        self.opened = opened
        self.onEdit = onEdit
        self.typeface = typeface
        self.ink = ink
        self.onInk = onInk
        _editing = editing
        _focus = focus
        self.placeholder = placeholder
        self.history = history
        self.writer = writer
        self.onHistory = onHistory
        self.caret = caret
        self.onReturn = onReturn
        self.onJoin = onJoin
        self.document = document
        self.kinds = kinds
        self.handle = handle
        self.align = align
        self.preset = preset
        self.retypeset = retypeset
    }

    // The view is handed over as a plain UIView, so CalamusTextView (and the
    // whole text-input protocol it answers) stays inside the package.
    public func makeUIView(context: Context) -> UIView {
        let view = opened.map { CalamusTextView(opened: $0) }
            ?? CalamusTextView(text: text, history: history?(), ink: ink?(), writer: writer, document: document, kinds: kinds, typeface: typeface)
        handle?.view = view
        view.setContentHuggingPriority(.defaultLow, for: .horizontal)
        view.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)
        return view
    }

    public func updateUIView(_ view: UIView, context: Context) {
        guard let view = view as? CalamusTextView else { return }
        view.placeholder = placeholder
        view.align = align
        view.preset = preset
        view.retypeset = retypeset
        view.onTextChange = { text = $0 }
        view.onHistoryChange = onHistory
        view.onEdit = onEdit
        view.onInkChange = onInk
        view.onFocusChange = { editing = $0 }
        view.onReturn = onReturn
        view.onBlocksChange = handle.map { handle in { handle.report($0, current: $1) } }
        view.onFindChange = handle.map { handle in { handle.reportFound($0, current: $1) } }
        view.onJoin = onJoin
        view.sync(text)
        if focus {
            let caret = caret
            // Not yet in a window on the pass that makes it.
            DispatchQueue.main.async {
                view.becomeFirstResponder()
                if let caret { view.placeCaret(caret) }
                focus = false
            }
        }
    }

    public func sizeThatFits(_ proposal: ProposedViewSize, uiView: UIView, context: Context) -> CGSize? {
        guard let uiView = uiView as? CalamusTextView else { return nil }
        guard let width = proposal.width, width.isFinite, width > 0 else { return nil }
        return CGSize(width: width, height: uiView.height(forWidth: width))
    }
}
/// The text's undo, as UIKit asks for it (Command-Z, the shortcut bar's
/// buttons, three-finger swipes): the editor's one history, of typing and
/// ink both.
final class CalamusUndo: UndoManager {
    private weak var view: CalamusTextView?

    init(_ view: CalamusTextView) {
        self.view = view
        super.init()
    }

    override var canUndo: Bool { view?.canUndoStep ?? false }
    override var canRedo: Bool { view?.canRedoStep ?? false }
    override func undo() { view?.undoStep() }
    override func redo() { view?.redoStep() }
    override var undoActionName: String { view?.undoStepName ?? "" }
    override var redoActionName: String { "" }
    override func undoMenuTitle(forUndoActionName actionName: String) -> String {
        actionName.isEmpty ? "Undo" : "Undo \(actionName)"
    }

    /// An undo menu's name for a step, by its code.
    static func name(_ code: String?) -> String {
        switch code {
        case "text.type": "Typing"
        case "text.delete": "Delete"
        case "ink.stroke": "Ink"
        case "ink.erase": "Erase"
        case "ink.paste": "Paste Ink"
        default: ""
        }
    }
}

/// Delete, over strokes picked (by a tap or the lasso).
@MainActor
final class CalamusInkMenu: NSObject, UIEditMenuInteractionDelegate {
    private weak var view: CalamusTextView?
    private lazy var interaction = UIEditMenuInteraction(delegate: self)
    private var around: CGRect = .null

    init(_ view: CalamusTextView) {
        self.view = view
        super.init()
        view.addInteraction(interaction)
    }

    func show(at point: CGPoint, around box: CGRect) {
        around = box
        interaction.presentEditMenu(with: UIEditMenuConfiguration(identifier: nil, sourcePoint: point))
    }

    func editMenuInteraction(_ interaction: UIEditMenuInteraction, menuFor configuration: UIEditMenuConfiguration,
                             suggestedActions: [UIMenuElement]) -> UIMenu? {
        UIMenu(children: [
            UIAction(title: "Delete", image: UIImage(systemName: "trash"), attributes: .destructive) { [weak self] _ in self?.view?.deleteInk() },
        ])
    }

    func editMenuInteraction(_ interaction: UIEditMenuInteraction, targetRectFor configuration: UIEditMenuConfiguration) -> CGRect {
        around
    }
}

#endif

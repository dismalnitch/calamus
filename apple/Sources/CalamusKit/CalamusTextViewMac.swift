// A text block edited in Calamus, on the Mac: the AppKit side of what
// `CalamusTextView` is on iPad. The text, selection, marked text and layout
// live in Rust (`CalamusEditor`); this view adapts AppKit's text input
// (`NSTextInputClient`) to it and draws the glyphs it hands back.
//
// The same walking skeleton: one font and its fallbacks, no undo. Unlike
// UIKit, AppKit draws nothing for us: the cursor, the selection and the
// flag on the cursor are drawn here. The cursor's flag is clicked to flip
// its side; the rest is in the context menu.
#if os(macOS)
import AppKit
import Carbon.HIToolbox
import CoreText
import CalamusFFI
import SwiftUI

final class CalamusTextView: NSView, @preconcurrency NSTextInputClient {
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
    /// The text last handed in from outside, or last reported out.
    private var synced: String

    var placeholder = "" { didSet { needsDisplay = true } }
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
        anchor = nil
        reload()
        touched()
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

    /// Whether the keyboard up now types right to left, once it's said.
    private var keyboardRightToLeft: Bool?
    /// Where a selection being stretched (shift, or a drag) is fixed.
    private var anchor: Int?
    /// The column up and down keep to, until the cursor moves sideways.
    private var goalX: Double?
    private var cursorShows = true
    private var blink: Timer?

    /// A view of `text`, taken up from `history` if there's one kept.
    /// `writer` is this device's person.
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
        synced = opened.text
        super.init(frame: .zero)
        isDocument = opened.document && editor != nil
        editor?.setStaysPut(on: CalamusSettings.cursorStaysPut.isOn)
        NotificationCenter.default.addObserver(
            self, selector: #selector(inkShownChanged), name: CalamusStyle.inkShownNotification, object: nil)
        NotificationCenter.default.addObserver(
            self, selector: #selector(staysPutChanged), name: UserDefaults.didChangeNotification, object: nil)
        NotificationCenter.default.addObserver(
            self, selector: #selector(keyboardChanged),
            name: NSTextInputContext.keyboardSelectionDidChangeNotification, object: nil)
        reload()
    }

    required init?(coder: NSCoder) { fatalError() }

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
        let current = isFocused ? blocks.firstIndex { $0.range.start <= at && at <= $0.range.end } : nil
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
        if editor.text() == before { edited(editor) }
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
        body(editor)
        anchor = nil
        goalX = nil
        touched()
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
        guard !visibleRect.contains(box) else { return }
        scrollToVisible(box)
    }

    /// Take the keyboard with the cursor at `offset`.
    func focusDocument(at offset: Int) {
        window?.makeFirstResponder(self)
        placeCaret(offset)
    }

    // Top-left origin, as the editor's lines are.
    override var isFlipped: Bool { true }

    // MARK: From outside

    /// The text as it is here.
    var text: String { editor?.text() ?? synced }

    /// Take text from outside (the block changed somewhere else). Text this
    /// view already has, or already reported, changes nothing.
    func sync(_ text: String) {
        guard text != synced else { return }
        synced = text
        guard let editor, editor.text() != text else { return }
        editor.setText(text: text)
        anchor = nil
        reload()
    }

    @objc private func inkShownChanged() {
        needsDisplay = true
    }

    override func viewDidChangeEffectiveAppearance() {
        super.viewDidChangeEffectiveAppearance()
        needsDisplay = true
    }

    /// How tall the text is set `width` wide.
    func height(forWidth width: CGFloat) -> CGFloat {
        guard let editor else { return lineHeight }
        editor.setWidth(width: Double(width))
        return CGFloat(editor.height())
    }

    override var intrinsicContentSize: NSSize {
        NSSize(width: NSView.noIntrinsicMetric, height: CGFloat(editor?.height() ?? Double(lineHeight)))
    }

    override func layout() {
        super.layout()
        editor?.setWidth(width: Double(bounds.width))
        reload()
        // Set at its own width, the paragraphs may sit somewhere else.
        reportBlocks()
    }

    // MARK: Focus

    override var acceptsFirstResponder: Bool { editor != nil }

    override func becomeFirstResponder() -> Bool {
        let became = super.becomeFirstResponder()
        if became {
            keyboardRightToLeft = Self.keyboardIsRightToLeft()
            onFocusChange?(true)
            startBlinking()
            needsDisplay = true
        }
        return became
    }

    override func resignFirstResponder() -> Bool {
        let resigned = super.resignFirstResponder()
        if resigned {
            // A run of typing ends when the text lets go of the keyboard.
            editor?.endStep()
            onFocusChange?(false)
            blink?.invalidate()
            blink = nil
            needsDisplay = true
        }
        return resigned
    }

    private var isFocused: Bool { window?.firstResponder === self }

    private func startBlinking() {
        blink?.invalidate()
        cursorShows = true
        blink = Timer.scheduledTimer(withTimeInterval: 0.55, repeats: true) { [weak self] _ in
            MainActor.assumeIsolated {
                guard let self else { return }
                self.cursorShows.toggle()
                self.needsDisplay = true
            }
        }
    }

    /// The cursor's just moved or the text changed: show it at once.
    private func touched() {
        reportBlocks()
        reportFound()
        if isFocused { startBlinking() }
        inputContext?.invalidateCharacterCoordinates()
        needsDisplay = true
    }

    /// Whether the current keyboard layout types a script that runs right
    /// to left.
    private static func keyboardIsRightToLeft() -> Bool? {
        guard let source = TISCopyCurrentKeyboardInputSource()?.takeRetainedValue(),
              let property = TISGetInputSourceProperty(source, kTISPropertyInputSourceLanguages) else { return nil }
        let languages = Unmanaged<CFArray>.fromOpaque(property).takeUnretainedValue() as? [String]
        guard let first = languages?.first else { return nil }
        return NSLocale.characterDirection(forLanguage: first) == .rightToLeft
    }

    /// The keyboard's language changed. At the edge of text that runs the
    /// other way from what's round it, the cursor goes to the side the new
    /// keyboard types on: where its letters will show.
    @objc private func keyboardChanged() {
        guard isFocused, let editor, let rightToLeft = Self.keyboardIsRightToLeft() else { return }
        keyboardRightToLeft = rightToLeft
        _ = editor.face(rightToLeft: rightToLeft)
        touched()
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
        guard let editor, editor.staysPut() != CalamusSettings.cursorStaysPut.isOn else { return }
        editor.setStaysPut(on: CalamusSettings.cursorStaysPut.isOn)
        needsDisplay = true
    }

    // MARK: Changes

    private var strokes: [InkStroke] = []
    /// Ink was taken off here: the strokes, to keep beside the history.
    var onInkChange: ((Data) -> Void)?
    /// The strokes a click picked, by id.
    private var inkSelection: Set<UInt64> = []
    /// How far from a stroke a click still lands on it.
    static let inkReach: CGFloat = 5

    private func strokeHit(_ event: NSEvent) -> UInt64? {
        CalamusInkCut.hit(strokes, at: convert(event.locationInWindow, from: nil), reach: Self.inkReach)
    }

    /// Take the picked strokes off.
    @objc func deleteInk(_ sender: Any? = nil) {
        guard let editor, !inkSelection.isEmpty else { return }
        editor.beginStep(code: "ink.erase")
        for id in inkSelection { _ = editor.removeStroke(id: id) }
        editor.endStep()
        inkSelection = []
        reload()
        inkChanged()
    }

    /// Ink went on or off: the history holds it, and the format kept beside
    /// it is written too, for a build that reads that.
    private func inkChanged() {
        guard let editor else { return }
        edited(editor)
        onInkChange?(editor.ink())
    }

    // MARK: Undo: one history for typing and ink

    private lazy var undoer = CalamusUndo(self)
    override var undoManager: UndoManager? { undoer }

    var canUndoStep: Bool { editor?.canUndo() ?? false }
    var canRedoStep: Bool { editor?.canRedo() ?? false }
    var undoStepName: String { CalamusUndo.name(editor?.undoCode()) }

    func undoStep() { applyHistory { $0.undo() } }
    func redoStep() { applyHistory { $0.redo() } }

    private func applyHistory(_ body: (CalamusEditor) -> Bool) {
        guard let editor else { return }
        inkSelection = []
        var did = false
        change { did = body($0) }
        guard did else { return }
        inkChanged()
        reportBlocks()
    }


    private func reload() {
        let before = lines.last.map { $0.top + $0.height }
        lines = editor?.lines() ?? []
        waitForPause()
        strokes = editor?.strokes() ?? []
        if before != lines.last.map({ $0.top + $0.height }) { invalidateIntrinsicContentSize() }
        needsDisplay = true
        reportFound()
    }

    /// Wraps every change to the text made here, then tells whoever's
    /// listening.
    private func change(_ body: (CalamusEditor) -> Void) {
        guard let editor else { return }
        body(editor)
        anchor = nil
        goalX = nil
        reload()
        touched()
        let now = editor.text()
        if now != synced {
            synced = now
            onTextChange?(now)
            edited(editor)
        }
    }

    private func cg(_ r: EditRect) -> CGRect {
        CGRect(x: r.x, y: r.y, width: r.width, height: r.height)
    }

    private func edit(_ r: NSRange) -> EditRange {
        EditRange(start: UInt32(max(0, r.location)), end: UInt32(max(0, r.location + r.length)))
    }

    // MARK: The cursor and the selection

    /// The end of the selection that moves: the one that isn't the anchor.
    private var head: Int {
        guard let editor else { return 0 }
        let s = editor.selection()
        guard let anchor else { return Int(s.end) }
        return anchor == Int(s.start) ? Int(s.end) : Int(s.start)
    }

    /// Where the moving end is, as a place.
    private var headPlace: EditPlace {
        guard let editor else { return EditPlace(offset: 0, affinity: .downstream) }
        let s = editor.selection()
        if s.start == s.end { return editor.caret() }
        return EditPlace(offset: UInt32(head), affinity: head == Int(s.end) ? .upstream : .downstream)
    }

    /// Put the cursor at `place`, or with `extending`, stretch the
    /// selection to it from where it's fixed.
    private func move(to place: EditPlace, extending: Bool) {
        guard let editor else { return }
        if extending {
            let fixed = anchor ?? head
            anchor = fixed
            let to = Int(place.offset)
            if to == fixed {
                editor.setCaret(at: place)
            } else {
                editor.setSelection(range: EditRange(start: UInt32(min(fixed, to)), end: UInt32(max(fixed, to))))
            }
        } else {
            anchor = nil
            editor.setCaret(at: place)
        }
        touched()
    }

    private func sideways(right: Bool, extending: Bool) {
        guard let editor else { return }
        goalX = nil
        let s = editor.selection()
        if !extending, s.start != s.end {
            // A selection gives way to the end the arrow points at.
            let ends = [EditPlace(offset: s.start, affinity: .downstream), EditPlace(offset: s.end, affinity: .upstream)]
            let xs = ends.map { editor.caretRect(at: $0).x }
            let pick = (xs[0] <= xs[1]) == right ? ends[1] : ends[0]
            return move(to: pick, extending: false)
        }
        guard let next = editor.placeBeside(at: headPlace, right: right) else { return }
        move(to: next, extending: extending)
    }

    private func vertical(lines count: Int32, extending: Bool) {
        guard let editor else { return }
        let from = headPlace
        let x = goalX ?? editor.caretRect(at: from).x
        let to = editor.placeByLines(at: from, lines: count, goalX: x)
            ?? EditPlace(offset: count < 0 ? 0 : editor.length(), affinity: .downstream)
        move(to: to, extending: extending)
        goalX = x
    }

    /// The line's end at the cursor's height, on the left or the right.
    private func lineEdge(right: Bool, extending: Bool) {
        guard let editor else { return }
        let r = editor.caretRect(at: headPlace)
        goalX = nil
        move(to: editor.closestPlace(x: right ? Double(bounds.width) + 1 : -1, y: r.y + r.height / 2), extending: extending)
    }

    private func byWord(forward: Bool, extending: Bool) {
        guard let editor else { return }
        goalX = nil
        let to = editor.offsetByUnits(
            offset: UInt32(head), unit: .word, edge: forward ? .end : .start, count: forward ? 1 : -1)
        move(to: EditPlace(offset: to, affinity: forward ? .upstream : .downstream), extending: extending)
    }

    private func deleteRange(_ range: EditRange) {
        guard range.start != range.end else { return }
        change { $0.replace(range: range, text: "") }
    }

    // MARK: Keys

    override func keyDown(with event: NSEvent) {
        interpretKeyEvents([event])
    }

    /// Command-B, I and K: `**`, `*` or a link round the selection, or off
    /// it.
    override func performKeyEquivalent(with event: NSEvent) -> Bool {
        guard window?.firstResponder === self,
              event.modifierFlags.intersection(.deviceIndependentFlagsMask) == .command,
              let key = event.charactersIgnoringModifiers?.lowercased() else {
            return super.performKeyEquivalent(with: event)
        }
        let mark: EditMark? = switch key {
        case "b": .strong
        case "i": .emphasis
        case "k": .link
        default: nil
        }
        guard let mark else { return super.performKeyEquivalent(with: event) }
        change { $0.toggleMark(mark: mark) }
        return true
    }

    @objc private func openLink(_ sender: NSMenuItem) {
        if let url = sender.representedObject as? URL { NSWorkspace.shared.open(url) }
    }

    override func doCommand(by selector: Selector) {
        guard let editor else { return }
        let s = editor.selection()
        switch selector {
        case #selector(moveLeft(_:)): sideways(right: false, extending: false)
        case #selector(moveRight(_:)): sideways(right: true, extending: false)
        case #selector(moveLeftAndModifySelection(_:)): sideways(right: false, extending: true)
        case #selector(moveRightAndModifySelection(_:)): sideways(right: true, extending: true)
        case #selector(moveUp(_:)): vertical(lines: -1, extending: false)
        case #selector(moveDown(_:)): vertical(lines: 1, extending: false)
        case #selector(moveUpAndModifySelection(_:)): vertical(lines: -1, extending: true)
        case #selector(moveDownAndModifySelection(_:)): vertical(lines: 1, extending: true)
        case #selector(moveWordLeft(_:)), #selector(moveWordBackward(_:)): byWord(forward: false, extending: false)
        case #selector(moveWordRight(_:)), #selector(moveWordForward(_:)): byWord(forward: true, extending: false)
        case #selector(moveWordLeftAndModifySelection(_:)), #selector(moveWordBackwardAndModifySelection(_:)):
            byWord(forward: false, extending: true)
        case #selector(moveWordRightAndModifySelection(_:)), #selector(moveWordForwardAndModifySelection(_:)):
            byWord(forward: true, extending: true)
        case #selector(moveToLeftEndOfLine(_:)), #selector(moveToBeginningOfLine(_:)):
            lineEdge(right: false, extending: false)
        case #selector(moveToRightEndOfLine(_:)), #selector(moveToEndOfLine(_:)):
            lineEdge(right: true, extending: false)
        case #selector(moveToLeftEndOfLineAndModifySelection(_:)), #selector(moveToBeginningOfLineAndModifySelection(_:)):
            lineEdge(right: false, extending: true)
        case #selector(moveToRightEndOfLineAndModifySelection(_:)), #selector(moveToEndOfLineAndModifySelection(_:)):
            lineEdge(right: true, extending: true)
        case #selector(moveToBeginningOfDocument(_:)):
            move(to: EditPlace(offset: 0, affinity: .downstream), extending: false)
        case #selector(moveToEndOfDocument(_:)):
            move(to: EditPlace(offset: editor.length(), affinity: .downstream), extending: false)
        case #selector(moveToBeginningOfDocumentAndModifySelection(_:)):
            move(to: EditPlace(offset: 0, affinity: .downstream), extending: true)
        case #selector(moveToEndOfDocumentAndModifySelection(_:)):
            move(to: EditPlace(offset: editor.length(), affinity: .downstream), extending: true)
        case #selector(deleteBackward(_:)) where !inkSelection.isEmpty, #selector(deleteForward(_:)) where !inkSelection.isEmpty:
            deleteInk()
        case #selector(cancelOperation(_:)) where !inkSelection.isEmpty:
            inkSelection = []
            needsDisplay = true
        case #selector(deleteBackward(_:)):
            if !joinBefore() { change { $0.deleteBackward() } }
        case #selector(deleteForward(_:)):
            if s.start != s.end {
                deleteRange(s)
            } else {
                deleteRange(EditRange(start: s.end, end: editor.offsetByClusters(offset: s.end, count: 1)))
            }
        case #selector(deleteWordBackward(_:)):
            if s.start != s.end {
                deleteRange(s)
            } else {
                let from = editor.offsetByUnits(offset: s.end, unit: .word, edge: .start, count: -1)
                deleteRange(EditRange(start: from, end: s.end))
            }
        case #selector(deleteToBeginningOfLine(_:)):
            let r = editor.caretRect(at: editor.caret())
            let from = editor.closestPlace(x: -1, y: r.y + r.height / 2).offset
            deleteRange(EditRange(start: min(from, s.start), end: s.end))
        case #selector(insertNewline(_:)):
            if !breakParagraph() { insertText("\n", replacementRange: NSRange(location: NSNotFound, length: 0)) }
        case #selector(insertLineBreak(_:)), #selector(insertNewlineIgnoringFieldEditor(_:)):
            insertText("\n", replacementRange: NSRange(location: NSNotFound, length: 0))
        case #selector(insertTab(_:)):
            insertText("\t", replacementRange: NSRange(location: NSNotFound, length: 0))
        case #selector(selectAll(_:)):
            selectAll(nil)
        default:
            break
        }
    }

    override func selectAll(_ sender: Any?) {
        guard let editor else { return }
        anchor = 0
        editor.setSelection(range: EditRange(start: 0, end: editor.length()))
        touched()
    }

    @objc func copy(_ sender: Any?) {
        guard let editor else { return }
        let s = editor.selection()
        guard s.start != s.end else { return }
        NSPasteboard.general.clearContents()
        NSPasteboard.general.setString(editor.textIn(range: s), forType: .string)
    }

    @objc func cut(_ sender: Any?) {
        guard let editor else { return }
        copy(sender)
        deleteRange(editor.selection())
    }

    @objc func paste(_ sender: Any?) {
        guard let text = NSPasteboard.general.string(forType: .string) else { return }
        insertText(text, replacementRange: NSRange(location: NSNotFound, length: 0))
    }

    // MARK: The mouse

    private func place(at event: NSEvent) -> EditPlace? {
        guard let editor else { return nil }
        let p = convert(event.locationInWindow, from: nil)
        return editor.closestPlace(x: Double(p.x), y: Double(p.y))
    }

    override func mouseDown(with event: NSEvent) {
        window?.makeFirstResponder(self)
        guard let editor else { return }
        let point = convert(event.locationInWindow, from: nil)
        if let flag = flagRect(), flag.insetBy(dx: -6, dy: -6).contains(point) {
            return flipSide(nil)
        }
        // A click on a stroke picks it (Delete takes it off); anywhere else
        // lets go of it.
        if let id = strokeHit(event) {
            inkSelection = [id]
            needsDisplay = true
            return
        }
        if !inkSelection.isEmpty {
            inkSelection = []
            needsDisplay = true
        }
        guard let place = place(at: event) else { return }
        // Command-click on a link opens it.
        if event.modifierFlags.contains(.command),
           let url = editor.linkAt(at: place.offset).flatMap(CalamusInline.url) {
            NSWorkspace.shared.open(url)
            return
        }
        goalX = nil
        if event.clickCount >= 2 {
            let unit: EditUnit = event.clickCount == 2 ? .word : .paragraph
            if let r = editor.unitRangeAt(offset: place.offset, unit: unit) {
                anchor = Int(r.start)
                editor.setSelection(range: r)
                return touched()
            }
        }
        if event.modifierFlags.contains(.shift) {
            return move(to: place, extending: true)
        }
        move(to: place, extending: false)
        // A click on a spot two places share takes the side the keyboard
        // types on.
        if let keyboardRightToLeft, editor.settle(rightToLeft: keyboardRightToLeft) { touched() }
        anchor = Int(editor.selection().end)
    }

    override func mouseDragged(with event: NSEvent) {
        guard let place = place(at: event) else { return }
        move(to: place, extending: true)
    }

    override func resetCursorRects() {
        addCursorRect(bounds, cursor: .iBeam)
    }

    /// Put the cursor on its other side and hold it there.
    @objc private func flipSide(_ sender: Any?) {
        guard let editor, editor.flipSide() else { return }
        anchor = nil
        touched()
    }

    @objc private func toggleStaysPut(_ sender: Any?) {
        CalamusSettings.cursorStaysPut.isOn.toggle()
    }

    override func menu(for event: NSEvent) -> NSMenu? {
        // On a stroke: that stroke's menu.
        if let id = strokeHit(event) {
            inkSelection = [id]
            needsDisplay = true
            let menu = NSMenu()
            menu.addItem(withTitle: "Delete Ink", action: #selector(deleteInk(_:)), keyEquivalent: "").target = self
            return menu
        }
        let menu = NSMenu()
        if let at = place(at: event), let url = editor?.linkAt(at: at.offset).flatMap(CalamusInline.url) {
            let open = menu.addItem(withTitle: "Open Link", action: #selector(openLink(_:)), keyEquivalent: "")
            open.representedObject = url
            menu.addItem(.separator())
        }
        menu.addItem(withTitle: "Cut", action: #selector(cut(_:)), keyEquivalent: "")
        menu.addItem(withTitle: "Copy", action: #selector(copy(_:)), keyEquivalent: "")
        menu.addItem(withTitle: "Paste", action: #selector(paste(_:)), keyEquivalent: "")
        menu.addItem(.separator())
        let flip = menu.addItem(withTitle: "Flip Typing Side", action: #selector(flipSide(_:)), keyEquivalent: "")
        flip.isEnabled = editor?.caretSide().choice ?? false
        let stays = menu.addItem(
            withTitle: CalamusSettings.cursorStaysPut.title, action: #selector(toggleStaysPut(_:)), keyEquivalent: "")
        stays.state = CalamusSettings.cursorStaysPut.isOn ? .on : .off
        for item in menu.items { item.target = self }
        menu.autoenablesItems = false
        return menu
    }

    // MARK: Drawing

    /// Where the cursor's flag is drawn, if it shows: where the cursor has
    /// two sides, or the keyboard runs against the text it's in.
    private func flag() -> (rect: CGRect, rightToLeft: Bool, held: Bool)? {
        guard let editor, isFocused else { return nil }
        let s = editor.selection()
        guard s.start == s.end else { return nil }
        let side = editor.caretSide()
        let typing = keyboardRightToLeft ?? side.rightToLeft
        let against = typing != side.rightToLeft
        guard side.choice || against else { return nil }
        let pointsLeft = side.choice ? side.rightToLeft : typing
        let caret = cg(editor.caretRect(at: editor.caret()))
        let rect = CGRect(x: pointsLeft ? caret.midX - 7 : caret.midX, y: caret.minY, width: 7, height: 7)
        return (rect, pointsLeft, side.held)
    }

    private func flagRect() -> CGRect? { flag()?.rect }

    override func draw(_ dirtyRect: NSRect) {
        guard let ctx = NSGraphicsContext.current?.cgContext, let editor else { return }
        if editor.length() == 0, !placeholder.isEmpty, editor.marked() == nil {
            let font = NSFont.systemFont(ofSize: size)
            let y = (lineHeight - font.boundingRectForFont.height) / 2
            (placeholder as NSString).draw(
                at: CGPoint(x: 0, y: max(0, y)),
                withAttributes: [.font: font, .foregroundColor: NSColor(CalamusStyle.placeholder)])
        }
        let accent = NSColor.controlAccentColor
        let selection = editor.selection()
        // The selection, behind the text.
        if selection.start != selection.end {
            let color = isFocused ? NSColor.selectedTextBackgroundColor : NSColor.unemphasizedSelectedTextBackgroundColor
            ctx.setFillColor(color.cgColor)
            for r in editor.selectionRects(range: selection) { ctx.fill(cg(r)) }
        }
        // What's being looked for, behind the text.
        CalamusFound.draw(editor, found: NSColor(CalamusStyle.found).cgColor,
                          current: NSColor(CalamusStyle.foundCurrent).cgColor, in: ctx)
        // Marked text: tinted, as the system does.
        if let marked = editor.marked() {
            ctx.setFillColor(accent.withAlphaComponent(0.15).cgColor)
            for r in editor.selectionRects(range: marked) { ctx.fill(cg(r)) }
        }
        // The stretch that typing is being kept in: a faint box.
        if isFocused {
            ctx.setFillColor(accent.withAlphaComponent(0.10).cgColor)
            ctx.setStrokeColor(accent.withAlphaComponent(0.45).cgColor)
            ctx.setLineWidth(1)
            for r in editor.keptInRects() {
                let path = CGPath(roundedRect: cg(r).insetBy(dx: -1.5, dy: 2), cornerWidth: 3, cornerHeight: 3, transform: nil)
                ctx.addPath(path)
                ctx.fillPath()
                ctx.addPath(path)
                ctx.strokePath()
            }
        }
        let text = NSColor(CalamusStyle.text)
        CalamusInline.draw(
            lines, fonts: fonts, faces: faceFonts, size: size,
            selection: isFocused ? selection : nil,
            colors: CalamusInlineColors(
                text: text.cgColor,
                faint: text.withAlphaComponent(0.28).cgColor,
                marker: text.withAlphaComponent(0.55).cgColor,
                link: accent.cgColor),
            in: ctx)
        // Ink on the text, over it.
        CalamusInk.draw(strokes, in: ctx)
        // Picked ink, boxed.
        if let box = CalamusInkCut.bounds(strokes.filter { inkSelection.contains($0.id) }.flatMap(\.points))?.insetBy(dx: -6, dy: -6) {
            let path = CGPath(roundedRect: box, cornerWidth: 5, cornerHeight: 5, transform: nil)
            ctx.saveGState()
            ctx.setFillColor(accent.withAlphaComponent(0.06).cgColor)
            ctx.addPath(path)
            ctx.fillPath()
            ctx.setStrokeColor(accent.cgColor)
            ctx.setLineWidth(1.25)
            ctx.setLineDash(phase: 0, lengths: [5, 3])
            ctx.addPath(path)
            ctx.strokePath()
            ctx.restoreGState()
        }
        // The cursor, and its flag.
        guard isFocused, selection.start == selection.end else { return }
        ctx.setFillColor(accent.cgColor)
        if cursorShows {
            ctx.fill(cg(editor.caretRect(at: editor.caret())))
        }
        if let flag = flag() {
            let r = flag.rect
            let tip = flag.rightToLeft ? r.minX : r.maxX
            let base = flag.rightToLeft ? r.maxX : r.minX
            let path = CGMutablePath()
            path.move(to: CGPoint(x: base, y: r.minY))
            path.addLine(to: CGPoint(x: tip, y: r.midY))
            path.addLine(to: CGPoint(x: base, y: r.maxY))
            path.closeSubpath()
            ctx.setStrokeColor(accent.cgColor)
            ctx.setLineWidth(1.5)
            ctx.setLineJoin(.round)
            if flag.held {
                ctx.addPath(path)
                ctx.fillPath()
            }
            ctx.addPath(path)
            ctx.strokePath()
        }
    }

    // MARK: NSTextInputClient

    func insertText(_ string: Any, replacementRange: NSRange) {
        let text = (string as? String) ?? (string as? NSAttributedString)?.string ?? ""
        change { editor in
            let range = replacementRange.location == NSNotFound
                ? (editor.marked() ?? editor.selection()) : edit(replacementRange)
            editor.replace(range: range, text: text)
        }
    }

    func setMarkedText(_ string: Any, selectedRange: NSRange, replacementRange: NSRange) {
        let text = (string as? String) ?? (string as? NSAttributedString)?.string ?? ""
        change { editor in
            if replacementRange.location != NSNotFound, editor.marked() == nil {
                editor.setSelection(range: edit(replacementRange))
            }
            editor.setMarkedText(text: text, selected: edit(selectedRange))
        }
    }

    func unmarkText() {
        change { $0.unmarkText() }
    }

    func selectedRange() -> NSRange {
        guard let s = editor?.selection() else { return NSRange(location: NSNotFound, length: 0) }
        return NSRange(location: Int(s.start), length: Int(s.end - s.start))
    }

    func markedRange() -> NSRange {
        guard let m = editor?.marked() else { return NSRange(location: NSNotFound, length: 0) }
        return NSRange(location: Int(m.start), length: Int(m.end - m.start))
    }

    func hasMarkedText() -> Bool { editor?.marked() != nil }

    func attributedSubstring(forProposedRange range: NSRange, actualRange: NSRangePointer?) -> NSAttributedString? {
        guard let editor, range.location != NSNotFound else { return nil }
        let length = Int(editor.length())
        let start = min(range.location, length)
        let end = min(range.location + range.length, length)
        actualRange?.pointee = NSRange(location: start, length: end - start)
        return NSAttributedString(string: editor.textIn(range: EditRange(start: UInt32(start), end: UInt32(end))))
    }

    func validAttributesForMarkedText() -> [NSAttributedString.Key] { [] }

    func firstRect(forCharacterRange range: NSRange, actualRange: NSRangePointer?) -> NSRect {
        guard let editor, let window else { return .zero }
        actualRange?.pointee = range
        let r = edit(range)
        let local = editor.selectionRects(range: r).first.map(cg)
            ?? cg(editor.caretRect(at: EditPlace(offset: r.start, affinity: .downstream)))
        return window.convertToScreen(convert(local, to: nil))
    }

    func characterIndex(for point: NSPoint) -> Int {
        guard let editor, let window else { return NSNotFound }
        let local = convert(window.convertPoint(fromScreen: point), from: nil)
        return Int(editor.closestPlace(x: Double(local.x), y: Double(local.y)).offset)
    }
}

/// A Calamus text view in SwiftUI. `text` is the block's text both ways;
/// `editing` says whether it has the keyboard; setting `focus` gives it the
/// keyboard once.
/// A Calamus editor as a SwiftUI view.
public struct CalamusField: NSViewRepresentable {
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
    /// The block's kept ink, read once when the view's made. Shown here;
    /// drawing on the Mac comes later; `onInk` is told when ink's deleted here.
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

    // The view is handed over as a plain NSView, so CalamusTextView (and the
    // whole text-input protocol it answers) stays inside the package.
    public func makeNSView(context: Context) -> NSView {
        let view = opened.map { CalamusTextView(opened: $0) }
            ?? CalamusTextView(text: text, history: history?(), ink: ink?(), writer: writer, document: document, kinds: kinds, typeface: typeface)
        handle?.view = view
        view.setContentHuggingPriority(.defaultLow, for: .horizontal)
        view.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)
        return view
    }

    public func updateNSView(_ view: NSView, context: Context) {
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
                view.window?.makeFirstResponder(view)
                if let caret { view.placeCaret(caret) }
                focus = false
            }
        }
    }

    public func sizeThatFits(_ proposal: ProposedViewSize, nsView: NSView, context: Context) -> CGSize? {
        guard let nsView = nsView as? CalamusTextView else { return nil }
        guard let width = proposal.width, width.isFinite, width > 0 else { return nil }
        return CGSize(width: width, height: nsView.height(forWidth: width))
    }
}
/// The text's undo, as AppKit asks for it (the Edit menu, Command-Z): the
/// editor's one history, of typing and ink both.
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

#endif

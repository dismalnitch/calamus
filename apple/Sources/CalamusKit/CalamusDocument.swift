// A draft as one Calamus document: what the page around the text view
// needs to know about its paragraphs, and how it asks for changes.
import Foundation
import Observation
import CalamusFFI

/// The page's line to a document's text view: the paragraphs as set (for
/// the margin beside them), and the changes the margin asks for.
@MainActor
@Observable
public final class DocumentHandle {
    public init() {}

    /// The paragraphs, in order: what each is and where it is, down from
    /// the top of the text view.
    public private(set) var blocks: [EditBlock] = []
    /// The paragraph the cursor's in, while the view has the keyboard.
    public private(set) var current: Int?
    /// The objects set as blocks (figures, tables), in the order of the
    /// text: what the host draws in the room above each one's caption.
    public private(set) var embeds: [EditEmbed] = []

    /// How many matches there are of what's being looked for (`find`),
    /// kept up as the text changes; 0 when nothing is.
    public private(set) var found = 0
    /// Which match is selected, from 0, if one is.
    public private(set) var foundCurrent: Int?

    @ObservationIgnored weak var view: CalamusTextView?

    func reportFound(_ count: Int, current: Int?) {
        if count != found { found = count }
        if current != foundCurrent { foundCurrent = current }
    }

    // MARK: Finding (calamus#49)

    /// Look for `term` in the text and highlight every match, as search
    /// matches: case and accents don't matter, nor Hebrew's vowel points
    /// and accents unless `term` has them. The first match from the cursor
    /// on is selected and scrolled into view. The same term again changes
    /// nothing; a blank one stops looking.
    public func find(_ term: String) {
        view?.find(term)
    }

    /// Select the next match (round from the end) and scroll to it.
    public func findNext() {
        view?.findStep(forward: true)
    }

    /// Select the match before (round from the start) and scroll to it.
    public func findPrevious() {
        view?.findStep(forward: false)
    }

    /// Stop looking: the highlights go, the selection stays on the match.
    public func endFind() {
        view?.find("")
    }

    func report(_ blocks: [EditBlock], current: Int?) {
        if blocks != self.blocks { self.blocks = blocks }
        if current != self.current { self.current = current }
        let embeds = view?.embeds() ?? []
        if embeds != self.embeds { self.embeds = embeds }
    }

    // MARK: Objects set as blocks (mamre#54)

    /// Puts a new object (a figure, a table) in as a paragraph of its own
    /// after the one the cursor's in: `caption` its text, `fields` (an
    /// `id`, the host's name for it, among them) kept with it. One step.
    @discardableResult
    public func insertEmbed(caption: String = "", fields: [String: String]) -> Bool {
        view?.insertEmbed(caption: caption, fields: fields) ?? false
    }

    /// Sets one of an object's fields (not its `id`). One step.
    public func setEmbedField(_ id: String, _ key: String, _ value: String) {
        view?.setEmbedField(id, key, value)
    }

    /// Puts `value` in one of an object's lists (a table's rows, say).
    public func embedListInsert(_ id: String, _ list: String, at index: Int, _ value: String) {
        view?.embedListInsert(id, list, at: index, value)
    }

    public func embedListRemove(_ id: String, _ list: String, at index: Int) {
        view?.embedListRemove(id, list, at: index)
    }

    public func embedListMove(_ id: String, _ list: String, from: Int, to: Int) {
        view?.embedListMove(id, list, from: from, to: to)
    }

    /// Room for paragraphs the page draws over (an equation, say): each
    /// at least `height` points tall, by where it starts. Replaces what was
    /// given before.
    public func setRoom(_ room: [(start: Int, height: CGFloat)]) {
        view?.room = room.map { EditRoom(start: UInt32($0.start), height: Double($0.height)) }
    }

    /// Make a paragraph a kind.
    public func turn(_ block: EditBlock, into kind: EditKind) {
        view?.setKind(kind, at: Int(block.range.start))
    }

    /// Move a paragraph up or down past its neighbour.
    public func shift(_ index: Int, by step: Int) {
        let to = index + step
        guard blocks.indices.contains(index), blocks.indices.contains(to) else { return }
        // Down: to before the paragraph after the neighbour, or the end.
        let before: UInt32? = step < 0
            ? blocks[to].range.start
            : (blocks.indices.contains(to + 1) ? blocks[to + 1].range.start : nil)
        view?.moveBlock(blocks[index], before: before)
    }

    /// Move paragraphs `from` together, in order, to just before paragraph
    /// `before`, or to the end when it's nil: a section, or a run of them.
    /// Before one of their own does nothing.
    public func move(_ from: ClosedRange<Int>, before: Int?) {
        move([from], before: before)
    }

    /// Move several runs of paragraphs (each a section, say) to just
    /// before paragraph `before`, or to the end: they land together, in
    /// the order they had. A target inside one of them does nothing.
    public func move(_ groups: [ClosedRange<Int>], before: Int?) {
        // In order, and runs that touch made one.
        let groups = groups.sorted { $0.lowerBound < $1.lowerBound }.reduce(into: [ClosedRange<Int>]()) { out, g in
            if let last = out.last, g.lowerBound <= last.upperBound + 1 {
                out[out.count - 1] = last.lowerBound...max(last.upperBound, g.upperBound)
            } else {
                out.append(g)
            }
        }
        guard !groups.isEmpty, let last = blocks.last,
              groups.allSatisfy({ blocks.indices.contains($0.lowerBound) && blocks.indices.contains($0.upperBound) }) else { return }
        if let before {
            guard blocks.indices.contains(before),
                  !groups.contains(where: { $0.lowerBound < before && before <= $0.upperBound }) else { return }
        }
        // Each run as its break and text: where the break is, and how long.
        // Moves are made one after another, so each later one's place is
        // worked out from what the earlier ones did.
        let end = Int(last.range.end)
        var spans = groups.map { g in
            (at: Int(blocks[g.lowerBound].range.start) - 1,
             length: Int(blocks[g.upperBound].range.end - blocks[g.lowerBound].range.start) + 1)
        }
        var target = before.map { Int(blocks[$0].range.start) - 1 } ?? end
        for i in spans.indices {
            let (at, length) = spans[i]
            // Already just before the target, or the target itself: it
            // stays, and the next still lands before the target.
            if target == at + length || target == at { continue }
            view?.moveBlock(EditBlock(range: EditRange(start: UInt32(at + 1), end: UInt32(at + length)),
                                      kind: .text, top: 0, height: 0),
                            before: target == end ? nil : UInt32(target + 1))
            func moved(_ x: Int) -> Int {
                if target < at, target <= x, x < at { return x + length }
                if target > at, at + length <= x, x < target { return x - length }
                return x
            }
            for j in spans.indices where j > i { spans[j].at = moved(spans[j].at) }
            // The next lands just after this one.
            target = target < at ? target + length : (target == end ? end : target)
        }
    }

    /// Replace paragraphs `from` with `text` (which may hold breaks), as
    /// one change, and put the caret after it.
    public func replace(_ from: ClosedRange<Int>, with text: String) {
        guard blocks.indices.contains(from.lowerBound), blocks.indices.contains(from.upperBound) else { return }
        view?.replaceBlocks(EditRange(start: blocks[from.lowerBound].range.start, end: blocks[from.upperBound].range.end),
                            with: text)
    }

    /// Replace the text in `range` (UTF-16, breaks and all) with `text`, as
    /// one change, and put the caret after it.
    public func replace(_ range: EditRange, with text: String) {
        view?.replaceBlocks(range, with: text)
    }

    /// Take a paragraph out, break and all.
    public func remove(_ block: EditBlock) {
        view?.removeBlock(block)
    }

    /// Take paragraphs `from` out together, as one change.
    public func remove(_ from: ClosedRange<Int>) {
        guard blocks.indices.contains(from.lowerBound), blocks.indices.contains(from.upperBound) else { return }
        view?.removeBlock(span(from))
    }

    /// Paragraphs `from` as one block.
    private func span(_ from: ClosedRange<Int>) -> EditBlock {
        EditBlock(range: EditRange(start: blocks[from.lowerBound].range.start, end: blocks[from.upperBound].range.end),
                  kind: blocks[from.lowerBound].kind, top: 0, height: 0)
    }

    /// Add a paragraph after the one the cursor's in (or last).
    public func add(_ text: String, kind: EditKind) {
        view?.addParagraph(text, kind: kind)
    }

    public func focus(at offset: Int) {
        view?.focusDocument(at: offset)
    }
}

/// The paragraphs as the margin shows them: a run of blank ones (empty, or
/// only spaces) belongs to the paragraph before it, so it moves and goes
/// with it and has no caret of its own. Blank ones at the very top are one
/// section. An object set as a block (a figure, a table) is never blank:
/// its caption may be empty, but it's there. Nor do blank ones join an
/// equation: the host draws its math in room below its lines, so a blank
/// line taken in would make the room part of the block, and the host,
/// sizing the room from the block, would ask for more each time (Return
/// after an equation ran away down the page).
func documentSections(_ blocks: [EditBlock], blank: (EditRange) -> Bool) -> [EditBlock] {
    var out: [EditBlock] = []
    for b in blocks {
        if b.kind != .embed, blank(b.range), out.last.map({ $0.kind != .equation }) == true, var last = out.popLast() {
            last.range = EditRange(start: last.range.start, end: b.range.end)
            last.height = b.top + b.height - last.top
            out.append(last)
        } else {
            out.append(b)
        }
    }
    return out
}

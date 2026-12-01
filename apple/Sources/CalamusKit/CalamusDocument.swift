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

    @ObservationIgnored weak var view: CalamusTextView?

    func report(_ blocks: [EditBlock], current: Int?) {
        if blocks != self.blocks { self.blocks = blocks }
        if current != self.current { self.current = current }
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

    /// Take a paragraph out, break and all.
    public func remove(_ block: EditBlock) {
        view?.removeBlock(block)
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
/// section.
func documentSections(_ blocks: [EditBlock], blank: (EditRange) -> Bool) -> [EditBlock] {
    var out: [EditBlock] = []
    for b in blocks {
        if blank(b.range), var last = out.popLast() {
            last.range = EditRange(start: last.range.start, end: b.range.end)
            last.height = b.top + b.height - last.top
            out.append(last)
        } else {
            out.append(b)
        }
    }
    return out
}

// A text taken up from its kept history, before there's a view for it:
// reading a long history takes a while, so a host can do it off the main
// thread and hand the result to `CalamusField`.
import CoreText
import Foundation
import CalamusFFI

/// A text opened for editing: its kept history read, its fonts loaded,
/// ready for a `CalamusField` to show. Make one on any thread (opening
/// reads the whole history, so not the main one, for a long text), then
/// pass it as the field's `opened`; the field then reads nothing itself.
///
/// It belongs to one field: the field edits it in place. Its `history()`
/// can be asked for from any thread, the field's edits included (the
/// editor takes turns), so a host can keep it off the main thread.
public nonisolated final class CalamusOpened: @unchecked Sendable {
    let editor: CalamusEditor?
    let loaded: [CalamusFont]
    let faces: CalamusFaces
    let typeface: CalamusTypeface
    let document: Bool
    /// Whether the ink handed over took.
    let hasInk: Bool
    /// The text as opened (a document's starts with its hidden break).
    let opened: String

    /// `text` taken up from `history`, as `CalamusField` would: see its
    /// parameters of the same names.
    public convenience init(
        text: String, history: Data? = nil, ink: Data? = nil, writer: String = "calamus",
        document: Bool = false, kinds: [EditKind] = [], typeface: CalamusTypeface = CalamusTypeface()
    ) {
        self.init(text: text, fresh: history == nil, ink: ink, document: document, kinds: kinds, typeface: typeface) { font, fallback in
            CalamusEditor.open(
                history: history ?? Data(), writer: writer,
                text: text, font: font, fallback: fallback,
                size: typeface.size, lineHeight: typeface.lineHeight, width: 300)
        }
    }

    /// An open text (`CalamusText`, which the host holds, saves and
    /// syncs), shown: the field edits that text itself, so what's typed is
    /// in what the host saves, and what another replica sends shows at
    /// once. `fresh`: the text has no history of its own yet, so a
    /// document takes its paragraphs' kinds from `kinds`.
    public convenience init(
        attaching text: CalamusText, ink: Data? = nil, fresh: Bool = false,
        document: Bool = false, kinds: [EditKind] = [], typeface: CalamusTypeface = CalamusTypeface()
    ) {
        self.init(text: text.text(), fresh: fresh, ink: ink, document: document, kinds: kinds, typeface: typeface) { font, fallback in
            CalamusEditor.attach(
                text: text, font: font, fallback: fallback,
                size: typeface.size, lineHeight: typeface.lineHeight, width: 300)
        }
    }

    private init(
        text: String, fresh: Bool, ink: Data?, document: Bool, kinds: [EditKind], typeface: CalamusTypeface,
        make: (EditorFont, [EditorFont]) -> CalamusEditor
    ) {
        self.typeface = typeface
        self.document = document
        let loaded = CalamusFonts.load(typeface)
        self.loaded = loaded
        let faces = CalamusFaces(typeface)
        self.faces = faces
        let editor = loaded.first.map { first in make(first.shaping, loaded.dropFirst().map(\.shaping)) }
        self.editor = editor
        var hasInk = false
        var opened = text
        if let editor {
            faces.apply(to: editor)
            #if os(macOS)
            // Ink drawn elsewhere (the iPad) shows here; drawing it here comes later.
            if let ink { hasInk = editor.setInk(bytes: ink) }
            #endif
            if document {
                editor.setDocument(on: true)
                // A document with no history yet takes its kinds from outside.
                if fresh {
                    for (block, kind) in zip(editor.blocks(), kinds) where kind != .text {
                        editor.setKindAt(offset: block.range.start, kind: kind)
                    }
                }
                opened = editor.text()
            }
            #if !os(macOS)
            if let ink { hasInk = editor.setInk(bytes: ink) }
            #endif
        }
        self.hasInk = hasInk
        self.opened = opened
    }

    /// The text as it is now (a document's starts with its hidden break).
    /// Any thread.
    public var text: String {
        editor?.text() ?? opened
    }

    /// The text's whole history as it is now, to keep: every edit, its
    /// kinds, its ink. Any thread. `nil` if no font loaded to edit with.
    public func history() -> Data? {
        editor?.history()
    }
}

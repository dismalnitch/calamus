// A text set by Calamus for print: at a fixed width, with nothing to
// edit, drawn into any CGContext (a PDF page's, say). It is set as the
// text view sets it (the same typeface, preset, kinds and room), so a page
// printed from it breaks its lines where the view does. Markdown's markers
// take no room and aren't drawn; what they mark is set in its face.
import CoreGraphics
import CoreText
import Foundation
import CalamusFFI

public final class CalamusPrint {
    /// The size the typeface is set at, and its lines' height.
    public let size: CGFloat
    public let lineHeight: CGFloat

    private let editor: CalamusEditor
    private let fonts: [CTFont]
    private let faceFonts: [CTFont?]

    /// `text`, taken up from `history` if there's one (as the text view
    /// does: its kinds, objects and marks), set `width` wide. A document
    /// with no history takes its paragraphs' kinds from `kinds`. Nil if the
    /// typeface's font can't be read.
    public init?(text: String, history: Data? = nil, document: Bool = false, kinds: [EditKind] = [],
                 typeface: CalamusTypeface = CalamusTypeface(), preset: EditPreset = .plain,
                 align: EditAlign = .start, width: CGFloat) {
        size = typeface.size
        lineHeight = typeface.lineHeight
        let loaded = CalamusFonts.load(typeface)
        guard let first = loaded.first else { return nil }
        fonts = loaded.map { CTFontCreateWithFontDescriptor($0.descriptor, typeface.size, nil) }
        let faces = CalamusFaces(typeface)
        faceFonts = faces.fonts(size: typeface.size)
        editor = CalamusEditor.open(
            history: history ?? Data(), writer: "print",
            text: text, font: first.shaping, fallback: loaded.dropFirst().map(\.shaping),
            size: typeface.size, lineHeight: typeface.lineHeight, width: Double(width))
        faces.apply(to: editor)
        if document {
            editor.setDocument(on: true)
            if history == nil {
                for (block, kind) in zip(editor.blocks(), kinds) where kind != .text {
                    editor.setKindAt(offset: block.range.start, kind: kind)
                }
            }
        }
        editor.setMarkersHidden(hidden: true)
        editor.setPreset(preset: preset)
        editor.setAlign(align: align)
        editor.setWidth(width: Double(width))
    }

    /// The text as set.
    public var text: String { editor.text() }

    /// The text in a UTF-16 range.
    public func text(in range: EditRange) -> String { editor.textIn(range: range) }

    /// Puts `text` in place of `range` (UTF-16 offsets) in this copy only:
    /// kinds and objects stay with the text round them, as in an edit.
    public func replace(_ range: EditRange, with text: String) {
        editor.replace(range: range, text: text)
    }

    /// A document's paragraphs, as set: where each is and what it is.
    public var blocks: [EditBlock] { editor.blocks() }

    /// A document's objects (figures, tables), each before its caption.
    public var embeds: [EditEmbed] { editor.embeds() }

    /// The lines, as set, top to bottom (y down, from the text's top).
    public var lines: [EditLine] { editor.lines() }

    /// How tall the whole text is set.
    public var height: CGFloat { CGFloat(editor.height()) }

    /// Room the host draws in, by paragraph (an equation, an object): each
    /// at least that tall, as `DocumentHandle.setRoom`.
    public func setRoom(_ room: [(start: Int, height: CGFloat)]) {
        editor.setRoom(room: room.map { EditRoom(start: UInt32($0.start), height: Double($0.height)) })
    }

    /// Draws `lines` (some of `self.lines`) into `ctx`, whose y runs down
    /// from the text's top, in `color`. Link text is underlined.
    public func draw(_ lines: [EditLine], in ctx: CGContext, color: CGColor) {
        // Markers aren't drawn at all, so the page's text has none.
        let lines = lines.map(Self.withoutMarkers)
        let clear = CGColor(gray: 0, alpha: 0)
        CalamusInline.draw(
            lines, fonts: fonts, faces: faceFonts, size: size, selection: nil,
            colors: CalamusInlineColors(text: color, faint: clear, marker: clear, link: color),
            in: ctx)
    }

    /// A line without its markers' glyphs.
    private static func withoutMarkers(_ line: EditLine) -> EditLine {
        let marker = CalamusGlyphStyle.marker.rawValue
        let kept = line.glyphIds.indices.filter { i in
            i >= line.glyphStyles.count || line.glyphStyles[i] & marker == 0
        }
        guard kept.count < line.glyphIds.count else { return line }
        func pick<T>(_ a: [T]) -> [T] { kept.compactMap { $0 < a.count ? a[$0] : nil } }
        var out = line
        out.glyphIds = pick(line.glyphIds)
        out.glyphX = pick(line.glyphX)
        out.glyphY = pick(line.glyphY)
        out.glyphFonts = pick(line.glyphFonts)
        out.glyphAdvances = pick(line.glyphAdvances)
        out.glyphStyles = Data(pick(Array(line.glyphStyles)))
        out.glyphSpans = pick(line.glyphSpans)
        return out
    }
}

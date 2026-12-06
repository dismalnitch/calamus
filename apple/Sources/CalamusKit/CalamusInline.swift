// Markdown's inline marks, drawn: bold and italic in their faces, the
// markers (`**`, `*`, `[`, `](url)`) faint, or plain while the cursor is in
// their span, and link text in the accent, underlined. The marks stay in
// the text as typed; the core reads them (calamus::inline) and says how
// each glyph is drawn (`EditLine.glyphStyles`).
import CoreGraphics
import CoreText
import Foundation
import CalamusFFI

/// How a glyph is drawn beyond its font: the bits of
/// `EditLine.glyphStyles` (calamus-ffi's `GLYPH_*`).
struct CalamusGlyphStyle: OptionSet, Hashable {
    let rawValue: UInt8
    static let bold = CalamusGlyphStyle(rawValue: 1)
    static let italic = CalamusGlyphStyle(rawValue: 2)
    /// The face has no font: the regular one, slanted or thickened.
    static let synthetic = CalamusGlyphStyle(rawValue: 4)
    static let marker = CalamusGlyphStyle(rawValue: 8)
    static let link = CalamusGlyphStyle(rawValue: 16)
    /// A superscript or subscript: drawn at `scriptScale` of the line's
    /// size (its `glyphY` has it raised or lowered already).
    static let script = CalamusGlyphStyle(rawValue: 32)
    /// calamus-ffi's `SCRIPT_SCALE`.
    static let scriptScale: CGFloat = 0.7
}

/// A typeface's bold, italic and bold italic, for shaping and drawing.
/// Any may be missing; its glyphs are then the regular face's, drawn
/// slanted or thickened.
nonisolated struct CalamusFaces {
    var bold: (shaping: EditorFont, descriptor: CTFontDescriptor)?
    var italic: (shaping: EditorFont, descriptor: CTFontDescriptor)?
    var boldItalic: (shaping: EditorFont, descriptor: CTFontDescriptor)?

    init(_ typeface: CalamusTypeface) {
        func load(_ data: Data?) -> (shaping: EditorFont, descriptor: CTFontDescriptor)? {
            guard let data, let shaping = try? EditorFont(data: data),
                  let descriptor = CTFontManagerCreateFontDescriptorFromData(data as CFData) else { return nil }
            return (shaping, descriptor)
        }
        bold = load(typeface.bold)
        italic = load(typeface.italic)
        boldItalic = load(typeface.boldItalic)
    }

    /// Hand them to the core, to shape with.
    func apply(to editor: CalamusEditor) {
        editor.setFaces(bold: bold?.shaping, italic: italic?.shaping, boldItalic: boldItalic?.shaping)
    }

    /// The drawing fonts, at `size`: bold, italic, bold italic.
    func fonts(size: CGFloat) -> [CTFont?] {
        [bold, italic, boldItalic].map { $0.map { CTFontCreateWithFontDescriptor($0.descriptor, size, nil) } }
    }
}

/// The colours marks are drawn in.
struct CalamusInlineColors {
    var text: CGColor
    /// A marker away from the cursor.
    var faint: CGColor
    /// A marker in the span the cursor's in.
    var marker: CGColor
    var link: CGColor
}

enum CalamusInline {
    /// Draws `lines`' glyphs into `ctx` (y down, as the text view's own
    /// coordinates). `fonts` are the regular face and its fallbacks;
    /// `faces` bold, italic and bold italic (see `CalamusFaces.fonts`);
    /// `size` the size they're made at. `selection` is the selection, in
    /// UTF-16 offsets, while the view has the keyboard: a marker in a span
    /// it touches is drawn plainly.
    static func draw(
        _ lines: [EditLine], fonts: [CTFont], faces: [CTFont?], size: CGFloat,
        selection: EditRange?, colors: CalamusInlineColors, in ctx: CGContext
    ) {
        ctx.textMatrix = .identity
        for line in lines {
            // The spans the selection is in.
            let active = Set(line.spans.indices.filter { i in
                guard let s = selection else { return false }
                let span = line.spans[i]
                return s.start <= span.end && span.start <= s.end
            })
            // Glyphs grouped by what they're drawn with.
            struct Key: Hashable {
                var font: Int
                var face: Int // 0 none, 1 bold, 2 italic, 3 bold italic
                var synthetic: Bool
                var ink: Int // 0 text, 1 faint, 2 marker, 3 link
                var script: Bool
            }
            var groups: [Key: (glyphs: [CGGlyph], positions: [CGPoint])] = [:]
            var order: [Key] = []
            // Link text, to underline: from, to.
            var underlines: [(CGFloat, CGFloat)] = []
            let styles = line.glyphStyles
            for i in line.glyphIds.indices {
                let style = CalamusGlyphStyle(rawValue: i < styles.count ? styles[i] : 0)
                let font = Int(line.glyphFonts[i])
                let face = font == 0 ? Int(style.intersection([.bold, .italic]).rawValue) : 0
                let span = i < line.glyphSpans.count ? Int(line.glyphSpans[i]) : -1
                let ink = style.contains(.marker) ? (active.contains(span) ? 2 : 1) : style.contains(.link) ? 3 : 0
                let key = Key(font: font, face: face, synthetic: face != 0 && style.contains(.synthetic), ink: ink,
                              script: style.contains(.script))
                if groups[key] == nil { order.append(key) }
                groups[key, default: ([], [])].glyphs.append(line.glyphIds[i])
                groups[key, default: ([], [])].positions.append(CGPoint(x: line.glyphX[i], y: -line.glyphY[i]))
                if style.contains(.link) {
                    let x0 = CGFloat(line.glyphX[i]), x1 = x0 + CGFloat(i < line.glyphAdvances.count ? line.glyphAdvances[i] : 0)
                    if let last = underlines.last, abs(last.1 - x0) < 0.5 {
                        underlines[underlines.count - 1].1 = x1
                    } else {
                        underlines.append((x0, x1))
                    }
                }
            }
            for key in order {
                guard let (glyphs, positions) = groups[key], key.font < fonts.count else { continue }
                var base: CTFont = fonts[key.font]
                if key.face != 0, !key.synthetic, let face = faces[key.face - 1] { base = face }
                let lineSize = CGFloat(line.size) * (key.script ? CalamusGlyphStyle.scriptScale : 1)
                var font = lineSize == size ? base : CTFontCreateCopyWithAttributes(base, lineSize, nil, nil)
                if key.synthetic, key.face & 2 != 0 {
                    // Italic with no italic: the upright, slanted.
                    var skew = CGAffineTransform(a: 1, b: 0, c: 0.21, d: 1, tx: 0, ty: 0)
                    font = CTFontCreateCopyWithAttributes(font, lineSize, &skew, nil)
                }
                let color: CGColor = switch key.ink {
                case 1: colors.faint
                case 2: colors.marker
                case 3: colors.link
                default: colors.text
                }
                ctx.saveGState()
                ctx.setFillColor(color)
                if key.synthetic, key.face & 1 != 0 {
                    // Bold with no bold: the regular, thickened.
                    ctx.setStrokeColor(color)
                    ctx.setLineWidth(lineSize * 0.035)
                    ctx.setLineJoin(.round)
                    ctx.setTextDrawingMode(.fillStroke)
                }
                ctx.translateBy(x: 0, y: line.baseline)
                ctx.scaleBy(x: 1, y: -1)
                CTFontDrawGlyphs(font, glyphs, positions, glyphs.count, ctx)
                ctx.restoreGState()
            }
            if !underlines.isEmpty {
                let lineSize = CGFloat(line.size)
                let y = CGFloat(line.baseline) + lineSize * 0.12
                ctx.saveGState()
                ctx.setStrokeColor(colors.link.copy(alpha: 0.6) ?? colors.link)
                ctx.setLineWidth(max(1, lineSize / 17))
                for (x0, x1) in underlines {
                    ctx.move(to: CGPoint(x: x0, y: y))
                    ctx.addLine(to: CGPoint(x: x1, y: y))
                }
                ctx.strokePath()
                ctx.restoreGState()
            }
        }
    }

    /// A link's url as typed, made one to open: `example.org` gets https.
    static func url(_ text: String) -> URL? {
        let text = text.trimmingCharacters(in: .whitespaces)
        if let url = URL(string: text), url.scheme != nil { return url }
        return URL(string: "https://" + text)
    }
}

// The fonts Calamus sets text in, on every platform: the same files, so the
// same glyphs. `CalamusTextView` (iPad) and `CalamusTextViewMac` shape and
// draw with them.
import CoreText
import Foundation
import CalamusFFI
import Synchronization

/// A font as Calamus uses it: the core's, to shape with, and CoreText's, to
/// draw with. Both are made once from the file's bytes and never change.
nonisolated struct CalamusFont: @unchecked Sendable {
    let shaping: EditorFont
    let descriptor: CTFontDescriptor
}

/// The fonts Calamus sets text in. Its own ship in this package (`Fonts/`,
/// copies of the repo's `fonts/`), so a host bundles none; they're handed
/// over as bytes, so every device shapes and draws the same glyphs.
nonisolated enum CalamusFonts {
    /// The body font first, then what to fall back to, in order.
    static let files = ["Inter-Regular.ttf", "NotoSansHebrew-Regular.ttf"]

    /// Calamus's own fonts, read from the package the first time they're
    /// asked for (from any thread), and kept.
    static let bundled: [CalamusFont] = {
        let fonts = files.compactMap { file -> CalamusFont? in
            let name = (file as NSString).deletingPathExtension
            let ext = (file as NSString).pathExtension
            guard let url = Bundle.module.url(forResource: name, withExtension: ext, subdirectory: "Fonts"),
                  let data = try? Data(contentsOf: url) else { return nil }
            return font(data)
        }
        // Without them no editor opens, and nothing else would say why.
        assert(fonts.count == files.count, "CalamusKit: its fonts didn't load from the package")
        return fonts
    }()

    /// The fonts for a typeface: its own first, if it has one that loads,
    /// then Calamus's own, to fall back to for what it lacks.
    static func load(_ typeface: CalamusTypeface) -> [CalamusFont] {
        let own = typeface.data.flatMap(font).map { [$0] } ?? []
        return own + typeface.fallbacks.compactMap(font) + bundled
    }

    /// A font from its file's bytes: taken up the first time, then the
    /// same one every time (a page of many texts in one typeface parses it
    /// once). Any thread; two asking for a new font at once may both parse
    /// it, and neither waits on the other.
    static func font(_ data: Data) -> CalamusFont? {
        if let kept = parsed.withLock({ $0[data] }) { return kept }
        guard let shaping = try? EditorFont(data: data),
              let descriptor = CTFontManagerCreateFontDescriptorFromData(data as CFData) else { return nil }
        let made = CalamusFont(shaping: shaping, descriptor: descriptor)
        parsed.withLock { $0[data] = made }
        return made
    }

    // Fonts are a handful (a host's typefaces, their faces and fallbacks),
    // so they're kept for good.
    private static let parsed = Mutex<[Data: CalamusFont]>([:])
}

/// What a text is set in: a font file of the host's (any OpenType or
/// TrueType font, handed over as bytes, so it shapes the same everywhere),
/// with Calamus's own to fall back to, and a size. With no file, it's
/// Calamus's own.
nonisolated public struct CalamusTypeface: Equatable, Sendable {
    public var data: Data?
    /// Fonts to try, in order, for what `data`'s lacks, before Calamus's
    /// own (a serif Hebrew beside a serif Latin, say).
    public var fallbacks: [Data]
    /// The type size, in points.
    public var size: CGFloat

    /// The font's bold, italic and bold italic, for Markdown's marks
    /// (`**bold**`, `*italic*`). Any left out is the regular font,
    /// thickened or slanted.
    public var bold: Data?
    public var italic: Data?
    public var boldItalic: Data?

    public init(data: Data? = nil, fallbacks: [Data] = [], size: CGFloat = 17,
                bold: Data? = nil, italic: Data? = nil, boldItalic: Data? = nil) {
        self.data = data
        self.fallbacks = fallbacks
        self.size = max(6, size)
        self.bold = bold
        self.italic = italic
        self.boldItalic = boldItalic
    }

    /// The lines' height: in the proportion of 17 on 24.
    public var lineHeight: CGFloat { (size * 24 / 17).rounded() }
}

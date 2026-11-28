// The fonts Calamus sets text in, on every platform: the same files, so the
// same glyphs. `CalamusTextView` (iPad) and `CalamusTextViewMac` shape and
// draw with them.
import CoreText
import Foundation
import CalamusFFI

/// The fonts Calamus sets text in. They're bundled (Support/Fonts) and
/// handed over as bytes, so every device shapes and draws the same glyphs.
enum CalamusFonts {
    /// The body font first, then what to fall back to, in order.
    static let files = ["Inter-Regular.ttf", "NotoSansHebrew-Regular.ttf"]

    /// Each font that loaded, for the core to shape with and for drawing.
    static let loaded: [(shaping: EditorFont, descriptor: CTFontDescriptor)] = files.compactMap { file in
        let name = (file as NSString).deletingPathExtension
        let ext = (file as NSString).pathExtension
        guard let url = Bundle.main.url(forResource: name, withExtension: ext),
              let data = try? Data(contentsOf: url),
              let shaping = try? EditorFont(data: data),
              let descriptor = CTFontManagerCreateFontDescriptorFromData(data as CFData) else { return nil }
        return (shaping, descriptor)
    }
}

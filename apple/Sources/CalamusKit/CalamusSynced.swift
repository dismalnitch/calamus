/// The text as this view and whoever holds it last agreed on it, and what
/// this view has said since that may still come back.
///
/// A view that's told its text (SwiftUI's update) can be told an old one:
/// what it reported itself a few letters ago, handed back after more was
/// typed. Taken for a change made elsewhere, it would undo those letters.
struct CalamusSynced {
    /// The text last handed in from outside, or last reported out.
    private(set) var text: String
    /// Hashes of the texts before it that haven't been seen to be past,
    /// oldest first.
    private var past: [Int] = []
    /// More than are ever on their way at once.
    private static let most = 256

    init(_ text: String) { self.text = text }

    /// The text changed here, and is being reported.
    mutating func report(_ now: String) {
        past.append(text.hashValue)
        if past.count > Self.most { past.removeFirst(past.count - Self.most) }
        text = now
    }

    /// Whether `told` is a change made outside, not this view's own words
    /// coming back.
    mutating func isNews(_ told: String) -> Bool {
        if told == text {
            past = []
            return false
        }
        if let i = past.lastIndex(of: told.hashValue) {
            past.removeFirst(i)
            return false
        }
        past = []
        text = told
        return true
    }
}

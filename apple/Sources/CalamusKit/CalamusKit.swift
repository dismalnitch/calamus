// CalamusKit's own pieces that aren't a view: the bridge's types, passed
// on so a host needs only `import CalamusKit`, and the editor's settings.
@_exported import CalamusFFI
import Foundation
import SwiftUI

/// An on-or-off setting of the editor's, kept on the device.
public struct CalamusSetting: Sendable {
    /// Where it's kept in `UserDefaults`.
    public let key: String
    public let title: String
    public let fallback: Bool

    public nonisolated var isOn: Bool {
        get { UserDefaults.standard.object(forKey: key) as? Bool ?? fallback }
        nonmutating set { UserDefaults.standard.set(newValue, forKey: key) }
    }
}

public enum CalamusSettings {
    /// Cursor Stays Put: everything typed goes in at the cursor, and the
    /// writer steps out of a phrase that runs the other way themself. A
    /// host that lists its settings declares one with the same key.
    public nonisolated static let cursorStaysPut = CalamusSetting(
        key: "calamus.cursorStaysPut", title: "Cursor Stays Put", fallback: false)
}

/// The colours the editor draws in. A host with a look of its own sets
/// them once, before any editor is shown; they should be dynamic colours
/// if the host has day and night.
public enum CalamusStyle {
    /// The text.
    public static var text: Color = .primary
    /// The placeholder shown while the text is empty.
    public static var placeholder: Color = .secondary
}

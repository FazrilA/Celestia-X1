import QtQuick
import CelestiaUI

// Crisp native Windows 11 vector glyph rendered via `Segoe Fluent Icons`.
// Zero emoji — tints cleanly to any Material You theme color.
Text {
    property string glyph: ""
    property int size: 15

    text: glyph
    font.family: "Segoe Fluent Icons"
    font.pixelSize: size
    color: Theme.textPrimary
    horizontalAlignment: Text.AlignHCenter
    verticalAlignment: Text.AlignVCenter
    renderType: Text.NativeRendering
}

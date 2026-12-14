pragma Singleton
import QtQuick

// NOTE: Never name QML properties `onSurface` or `onPrimary` when `surface` or `primary`
// exist, because QML treats `on<Name>` as a signal handler collision!
QtObject {
    id: theme

    readonly property bool darkMode: Core.darkMode
    readonly property color background: Core.colorBackground
    readonly property color surface: Core.colorSurface
    readonly property color surfaceContainer: Core.colorSurfaceContainer
    readonly property color surfaceContainerHigh: Core.colorSurfaceContainerHigh
    readonly property color accent: Core.colorPrimary
    readonly property color textOnAccent: Core.colorOnPrimary
    readonly property color accentSecondary: Core.colorSecondary
    readonly property color textPrimary: Core.colorOnSurface
    readonly property color textSecondary: Core.colorOnSurfaceVariant
    readonly property color outline: Core.colorOutline
    readonly property color error: Core.colorError
    readonly property color success: darkMode ? "#8CD9A5" : "#126137"
    readonly property color positive: darkMode ? "#A6E3A1" : success
    readonly property color upload: darkMode ? accent : "#175C91"
    readonly property color warning: darkMode ? "#FFD080" : "#9A5B00"

    readonly property real surfaceOpacity: Core.surfaceOpacity
    readonly property int radiusSmall: 10
    readonly property int radiusMedium: 16
    readonly property int radiusLarge: 22
}

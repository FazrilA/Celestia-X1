import QtQuick
import CelestiaUI

StyledRect {
    id: root

    property string imageSource: ""
    property real cropZoom: 1
    property real cropX: 0
    property real cropY: 0
    property string widgetStyle: "filled"
    property bool adaptiveBar: false
    property bool hovered: false
    property bool interactive: true
    property real textScale: 1
    signal activated()

    readonly property bool isGif: imageSource.toLowerCase().endsWith(".gif")
    readonly property size decodeSize: imageSource ? WinSurface.x1MediaSize(imageSource) : Qt.size(0, 0)
    readonly property Image loadedImage: media.item as Image
    readonly property int imageStatus: !imageSource ? Image.Null : !media.active ? Image.Error
        : loadedImage ? loadedImage.status : Image.Loading
    readonly property real sourceWidth: loadedImage ? Math.max(1, loadedImage.implicitWidth) : width
    readonly property real sourceHeight: loadedImage ? Math.max(1, loadedImage.implicitHeight) : height
    readonly property real imageScale: imageStatus === Image.Ready
        ? Math.max(width / sourceWidth, height / sourceHeight) * cropZoom
        : 1
    readonly property real mediaWidth: Math.max(width, sourceWidth * imageScale)
    readonly property real mediaHeight: Math.max(height, sourceHeight * imageScale)
    readonly property real imageOverflowX: Math.max(0, mediaWidth - width)
    readonly property real imageOverflowY: Math.max(0, mediaHeight - height)
    readonly property real pillBorderWidth: !hovered && widgetStyle === "outlined" ? 1 : 0

    implicitWidth: 40
    implicitHeight: 40
    radius: widgetStyle === "capsule" ? Math.round(Math.min(width, height) * 0.5)
            : widgetStyle === "minimal" ? 8
            : widgetStyle === "outlined" ? 10 : 12
    clip: true
    color: hovered ? Theme.accent
           : adaptiveBar || widgetStyle === "minimal" ? "transparent"
           : widgetStyle === "outlined" ? Qt.rgba(Theme.surface.r, Theme.surface.g, Theme.surface.b, 0.34)
           : Theme.surfaceContainerHigh
    border.width: 0
    border.color: Qt.rgba(Theme.outline.r, Theme.outline.g, Theme.outline.b, 0.52)

    Loader {
        id: media
        active: root.decodeSize.width > 0 && root.decodeSize.height > 0
        x: (root.width - root.mediaWidth) * 0.5 - root.cropX * (root.width - root.mediaWidth) * 0.5
        y: (root.height - root.mediaHeight) * 0.5 - root.cropY * (root.height - root.mediaHeight) * 0.5
        width: root.mediaWidth
        height: root.mediaHeight
        sourceComponent: root.isGif ? animatedImage : stillImage
    }

    ShaderEffect {
        anchors.fill: parent
        visible: root.imageStatus === Image.Ready
        property variant source: media.item
        property vector2d size: Qt.vector2d(Math.max(1, width), Math.max(1, height))
        property real radius: root.radius
        property vector2d uvScale: Qt.vector2d(root.width / Math.max(1, media.width), root.height / Math.max(1, media.height))
        property vector2d uvOffset: Qt.vector2d(-media.x / Math.max(1, media.width), -media.y / Math.max(1, media.height))
        fragmentShader: "qrc:/CelestiaUI/shaders/x1_crop_image.frag.qsb"
    }

    Component {
        id: stillImage
        Image {
            anchors.fill: parent
            source: media.active ? root.imageSource : ""
            sourceSize: root.decodeSize
            fillMode: Image.PreserveAspectFit
            smooth: true
            asynchronous: true
            cache: false
            visible: false
        }
    }

    Component {
        id: animatedImage
        AnimatedImage {
            anchors.fill: parent
            source: media.active ? root.imageSource : ""
            sourceSize: root.decodeSize
            fillMode: Image.PreserveAspectFit
            smooth: true
            asynchronous: true
            cache: false
            playing: root.visible && !!root.Window.window && root.Window.window.visible
            visible: false
        }
    }

    Text {
        objectName: "x1Fallback"
        anchors.centerIn: parent
        text: "X1"
        font.pixelSize: Math.max(7, Math.round(13 * root.textScale))
        font.bold: true
        color: root.hovered ? Theme.textOnAccent : Theme.textPrimary
        visible: root.imageStatus !== Image.Ready
    }

    Rectangle {
        anchors.fill: parent
        radius: root.radius
        color: "transparent"
        border.width: root.pillBorderWidth
        border.color: root.border.color
    }

    MouseArea {
        anchors.fill: parent
        enabled: root.interactive
        hoverEnabled: true
        cursorShape: Qt.PointingHandCursor
        onEntered: root.hovered = true
        onExited: root.hovered = false
        onClicked: root.activated()
    }
}

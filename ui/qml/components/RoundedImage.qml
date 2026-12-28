import QtQuick
import CelestiaUI

// True GPU SDF Rounded-Corner Image (anti-aliased corners — never sticks out square!)
Item {
    id: root

    property url source: ""
    property real radius: 12
    property bool cacheImage: true
    property int fillMode: Image.PreserveAspectCrop
    property real imageScale: 1.0
    readonly property int status: img.status

    Image {
        id: img
        objectName: "roundedImageSource"
        anchors.fill: parent
        source: root.visible && (!root.Window.window || root.Window.window.visible) ? root.source : ""
        sourceSize: Qt.size(Math.max(1, Math.ceil(root.width * root.imageScale * Screen.devicePixelRatio)),
                            Math.max(1, Math.ceil(root.height * root.imageScale * Screen.devicePixelRatio)))
        fillMode: root.fillMode
        smooth: true
        asynchronous: true
        cache: root.cacheImage
        visible: false
        layer.enabled: root.visible && (!root.Window.window || root.Window.window.visible)
        layer.smooth: true
    }

    ShaderEffect {
        anchors.fill: parent
        visible: img.status === Image.Ready
        property variant source: img
        property vector2d size: Qt.vector2d(Math.max(1, width), Math.max(1, height))
        property real radius: root.radius
        fragmentShader: "qrc:/CelestiaUI/shaders/rounded_image.frag.qsb"
    }
}

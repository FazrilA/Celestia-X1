import QtQuick

// Only outer window surfaces opt into this mask; inner cards keep StyledRect.
StyledRect {
    id: surface
    property vector4d cornerRadii: Qt.vector4d(radius, radius, radius, radius)
    property size textureBounds: Qt.size(width, height)
    property color fillColor: "transparent"
    property point fillOrigin: Qt.point(0, 0)
    property var fillOccluders: []
    Behavior on fillColor { ColorAnimation { duration: 220; easing.type: Easing.OutCubic } }
    function occluder(index, radii) {
        const card = fillOccluders[index]
        if (!card) return Qt.vector4d(0, 0, 0, 0)
        if (radii) return card.radii
        return Qt.vector4d(card.x - fillOrigin.x, card.y - fillOrigin.y, card.width, card.height)
    }

    // Correct only the fill underneath higher cards, never the text or controls.
    ShaderEffect {
        anchors.fill: parent
        z: -1
        visible: surface.fillColor.a > 0
        property color fillColor: surface.fillColor
        property vector2d size: Qt.vector2d(width, height)
        property vector4d rect0: surface.occluder(0, false)
        property vector4d rect1: surface.occluder(1, false)
        property vector4d rect2: surface.occluder(2, false)
        property vector4d rect3: surface.occluder(3, false)
        property vector4d rect4: surface.occluder(4, false)
        property vector4d radii0: surface.occluder(0, true)
        property vector4d radii1: surface.occluder(1, true)
        property vector4d radii2: surface.occluder(2, true)
        property vector4d radii3: surface.occluder(3, true)
        property vector4d radii4: surface.occluder(4, true)
        property vector4d opacities: Qt.vector4d(surface.fillOccluders[0]?.opacity || 0,
            surface.fillOccluders[1]?.opacity || 0, surface.fillOccluders[2]?.opacity || 0,
            surface.fillOccluders[3]?.opacity || 0)
        property real opacity4: surface.fillOccluders[4]?.opacity || 0
        fragmentShader: "qrc:/CelestiaUI/shaders/surface_fill.frag.qsb"
    }
    // Qt's explicit layer textureSize uses physical pixels and bypasses automatic DPR scaling.
    layer.textureSize: Qt.size(Math.max(1, Math.ceil(textureBounds.width * Screen.devicePixelRatio)),
                               Math.max(1, Math.ceil(textureBounds.height * Screen.devicePixelRatio)))
    clip: true
    layer.enabled: width > 0 && height > 0
    layer.smooth: true
    layer.effect: ShaderEffect {
        property variant source
        property vector2d size: Qt.vector2d(surface.width, surface.height)
        property vector4d radii: surface.cornerRadii
        fragmentShader: "qrc:/CelestiaUI/shaders/surface_mask.frag.qsb"
    }
}

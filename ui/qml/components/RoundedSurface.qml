import QtQuick

// Only outer window surfaces opt into this mask; inner cards keep StyledRect.
StyledRect {
    id: surface
    property vector4d cornerRadii: Qt.vector4d(radius, radius, radius, radius)
    property size textureBounds: Qt.size(width, height)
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

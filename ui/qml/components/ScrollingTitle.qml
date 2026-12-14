import QtQuick

Item {
    id: root

    property string text: ""
    property alias font: label.font
    property alias color: label.color
    property string animationStyle: "scroll-hold"
    property real speed: 35
    property int holdMs: 2500
    property bool active: true

    readonly property string displayText: text.replace(/[\r\n]+/g, " ")
    readonly property real leadingInset: Math.max(0, -metrics.boundingRect.x)
    readonly property real renderedWidth: Math.ceil(Math.max(metrics.advanceWidth,
        metrics.boundingRect.x + metrics.boundingRect.width) + leadingInset)
    readonly property real overflow: Math.max(0, renderedWidth - width)
    readonly property bool cyclic: animationStyle === "left" || animationStyle === "right"
    readonly property bool canAnimate: active && visible && enabled && width > 0 && overflow > 0
        && (cyclic || animationStyle === "bounce" || animationStyle === "bounce-ease"
            || animationStyle === "scroll-hold")
    readonly property real pixelsPerSecond: isFinite(speed) && speed > 0 ? speed : 35
    readonly property real cycleWidth: renderedWidth
    readonly property int travelMs: Math.max(1, Math.round(overflow / pixelsPerSecond * 1000))
    property real offset: 0
    property bool ready: false

    implicitHeight: Math.ceil(Math.max(metrics.height, label.implicitHeight)) + 2
    clip: true

    function startMotion() {
        if (!canAnimate) return
        if (cyclic) loopMotion.start()
        else shuttleMotion.start()
    }

    function resetMotion() {
        if (!ready) return
        loopMotion.stop()
        shuttleMotion.stop()
        offset = 0
        // Coalesce layout/font changes so the new rendered metrics are settled.
        Qt.callLater(startMotion)
    }

    onTextChanged: resetMotion()
    onFontChanged: resetMotion()
    onWidthChanged: resetMotion()
    onRenderedWidthChanged: resetMotion()
    onAnimationStyleChanged: resetMotion()
    onSpeedChanged: resetMotion()
    onHoldMsChanged: resetMotion()
    onCanAnimateChanged: resetMotion()
    Component.onCompleted: {
        ready = true
        resetMotion()
    }

    TextMetrics {
        id: metrics
        font: label.font
        text: root.displayText
        renderType: Text.NativeRendering
    }

    Text {
        id: label
        x: root.leadingInset + (root.animationStyle === "right" ? root.offset : -root.offset)
        width: Math.max(0, (root.canAnimate ? root.renderedWidth : root.width) - root.leadingInset)
        height: root.height
        text: root.displayText
        textFormat: Text.PlainText
        font.pixelSize: 13
        font.bold: true
        horizontalAlignment: Text.AlignLeft
        verticalAlignment: Text.AlignVCenter
        elide: root.canAnimate ? Text.ElideNone : Text.ElideRight
        renderType: Text.NativeRendering
    }

    Text {
        visible: root.canAnimate && root.cyclic
        x: label.x + (root.animationStyle === "right" ? -root.cycleWidth : root.cycleWidth)
        width: label.width
        height: root.height
        text: root.displayText
        textFormat: Text.PlainText
        font: label.font
        color: label.color
        horizontalAlignment: Text.AlignLeft
        verticalAlignment: Text.AlignVCenter
        renderType: Text.NativeRendering
    }

    NumberAnimation {
        id: loopMotion
        target: root
        property: "offset"
        from: 0
        to: root.cycleWidth
        duration: Math.max(1, Math.round(root.cycleWidth / root.pixelsPerSecond * 1000))
        loops: Animation.Infinite
    }

    SequentialAnimation {
        id: shuttleMotion
        loops: Animation.Infinite
        PauseAnimation { duration: root.animationStyle === "scroll-hold" ? Math.max(0, root.holdMs) : 0 }
        NumberAnimation {
            target: root
            property: "offset"
            from: 0
            to: root.overflow
            duration: root.travelMs
            easing.type: root.animationStyle === "bounce-ease" ? Easing.InOutSine : Easing.Linear
        }
        PauseAnimation { duration: root.animationStyle === "scroll-hold" ? Math.max(0, root.holdMs) : 0 }
        NumberAnimation {
            target: root
            property: "offset"
            from: root.overflow
            to: 0
            duration: root.travelMs
            easing.type: root.animationStyle === "bounce-ease" ? Easing.InOutSine : Easing.Linear
        }
    }
}

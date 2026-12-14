pragma Singleton
import QtQuick

QtObject {
    readonly property var config: Core.presentationConfig || ({})
    readonly property string header: config.settings_header_font || Qt.application.font.family
    readonly property string subheader: config.settings_subheader_font || Qt.application.font.family
    readonly property string body: config.settings_body_font || Qt.application.font.family
    readonly property int headerSize: config.settings_header_size || 17
    readonly property int subheaderSize: config.settings_subheader_size || 13
    readonly property int bodySize: config.settings_body_size || 12
}

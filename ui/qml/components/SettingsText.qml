import QtQuick
import CelestiaUI

Text {
    enum Level { Body, Subheader, Header }
    property int level: SettingsText.Body
    font.family: level === SettingsText.Header ? SettingsFonts.header
               : level === SettingsText.Subheader ? SettingsFonts.subheader : SettingsFonts.body
    font.pixelSize: level === SettingsText.Header ? SettingsFonts.headerSize
                  : level === SettingsText.Subheader ? SettingsFonts.subheaderSize : SettingsFonts.bodySize
    color: Theme.textPrimary
    textFormat: Text.PlainText
}

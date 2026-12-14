import QtQuick
import QtQuick.Layouts
import CelestiaUI

// Keyless Open-Meteo Weather Popout View (auto-detects user's IP city by default, or enter any city)
// Uses crisp vector WeatherIcon.qml — ZERO missing glyph tofu boxes!
Item {
    id: root

    readonly property var w: Core.weather || ({})
    readonly property bool ready: !!(w && w.available)

    ColumnLayout {
        anchors.fill: parent
        spacing: 9

        // City Search & Refresh Row
        RowLayout {
            Layout.fillWidth: true
            spacing: 6

            StyledRect {
                Layout.fillWidth: true
                Layout.preferredHeight: 34
                radius: 9
                color: Qt.rgba(Theme.surfaceContainer.r, Theme.surfaceContainer.g, Theme.surfaceContainer.b, 0.90)
                border.width: cityInput.activeFocus ? 1.5 : 1
                border.color: cityInput.activeFocus
                              ? Theme.accent
                              : Qt.rgba(Theme.outline.r, Theme.outline.g, Theme.outline.b, 0.4)

                RowLayout {
                    anchors.fill: parent
                    anchors.leftMargin: 9
                    anchors.rightMargin: 8
                    spacing: 6
                    FluentIcon { glyph: "\uE707"; size: 12; color: Theme.accent }
                    TextInput {
                        id: cityInput
                        Layout.fillWidth: true
                        font.pixelSize: 12
                        color: Theme.textPrimary
                        selectionColor: Theme.accent
                        clip: true
                        text: root.w.location || "Auto"
                        onAccepted: {
                            const loc = text.trim()
                            if (loc.length > 0) {
                                Core.setWeatherLocation(loc)
                                focus = false
                            }
                        }
                    }
                }
            }

            StyledRect {
                Layout.preferredWidth: 34
                Layout.preferredHeight: 34
                radius: 9
                color: refMa.containsMouse ? Theme.accent : Theme.surfaceContainerHigh
                FluentIcon {
                    anchors.centerIn: parent
                    glyph: "\uE72C"
                    size: 13
                    color: refMa.containsMouse ? Theme.textOnAccent : Theme.textPrimary
                }
                MouseArea {
                    id: refMa
                    anchors.fill: parent
                    hoverEnabled: true
                    cursorShape: Qt.PointingHandCursor
                    onClicked: Core.refreshWeather()
                }
            }
        }

        // Main Hero Weather Card
        StyledRect {
            Layout.fillWidth: true
            Layout.preferredHeight: 118
            radius: Theme.radiusSmall
            color: Qt.rgba(Theme.surfaceContainer.r, Theme.surfaceContainer.g, Theme.surfaceContainer.b, 0.88)
            border.width: 1
            border.color: Qt.rgba(Theme.accent.r, Theme.accent.g, Theme.accent.b, 0.35)

            RowLayout {
                anchors.fill: parent
                anchors.margins: 14
                spacing: 14

                StyledRect {
                    Layout.preferredWidth: 66
                    Layout.preferredHeight: 66
                    radius: 18
                    color: Qt.rgba(Theme.accent.r, Theme.accent.g, Theme.accent.b, 0.20)
                    WeatherIcon {
                        anchors.centerIn: parent
                        kind: root.w.icon_kind || "cloudy"
                        size: 36
                        color: Theme.accent
                    }
                }

                ColumnLayout {
                    Layout.fillWidth: true
                    spacing: 2

                    Text {
                        text: root.ready ? (root.w.temp_c + "°C") : "--°C"
                        font.pixelSize: 34
                        font.bold: true
                        color: Theme.textPrimary
                    }

                    Text {
                        Layout.fillWidth: true
                        text: root.ready ? (root.w.condition || "Clear") : "Loading weather..."
                        font.pixelSize: 13
                        font.bold: true
                        color: Theme.accent
                        elide: Text.ElideRight
                    }

                    Text {
                        Layout.fillWidth: true
                        text: root.ready
                              ? ("Feels " + root.w.feels_like_c + "° • L " + root.w.min_c + "° / H " + root.w.max_c + "°")
                              : (root.w.location || "Detecting location...")
                        font.pixelSize: 11
                        color: Theme.textSecondary
                        elide: Text.ElideRight
                    }
                }
            }
        }

        // Humidity & Wind Pills (Crisp Water Droplet & Wind Vector Icons!)
        RowLayout {
            Layout.fillWidth: true
            spacing: 7

            StyledRect {
                Layout.fillWidth: true
                Layout.preferredHeight: 46
                radius: Theme.radiusSmall
                color: Qt.rgba(Theme.surfaceContainer.r, Theme.surfaceContainer.g, Theme.surfaceContainer.b, 0.84)
                RowLayout {
                    anchors.fill: parent
                    anchors.margins: 10
                    spacing: 9
                    WeatherIcon { kind: "humidity"; size: 17; color: Theme.accent }
                    Column {
                        Layout.fillWidth: true
                        Text { text: "Humidity"; font.pixelSize: 9; color: Theme.textSecondary }
                        Text {
                            text: root.ready ? (root.w.humidity + "%") : "--%"
                            font.pixelSize: 13; font.bold: true; color: Theme.textPrimary
                        }
                    }
                }
            }

            StyledRect {
                Layout.fillWidth: true
                Layout.preferredHeight: 46
                radius: Theme.radiusSmall
                color: Qt.rgba(Theme.surfaceContainer.r, Theme.surfaceContainer.g, Theme.surfaceContainer.b, 0.84)
                RowLayout {
                    anchors.fill: parent
                    anchors.margins: 10
                    spacing: 9
                    WeatherIcon { kind: "wind"; size: 17; color: Theme.accentSecondary }
                    Column {
                        Layout.fillWidth: true
                        Text { text: "Wind"; font.pixelSize: 9; color: Theme.textSecondary }
                        Text {
                            text: root.ready ? (root.w.wind_kmh + " km/h") : "-- km/h"
                            font.pixelSize: 13; font.bold: true; color: Theme.textPrimary
                        }
                    }
                }
            }
        }

        // 6-Hour Hourly Forecast
        StyledRect {
            Layout.fillWidth: true
            Layout.fillHeight: true
            radius: Theme.radiusSmall
            color: Qt.rgba(Theme.surfaceContainer.r, Theme.surfaceContainer.g, Theme.surfaceContainer.b, 0.84)

            ColumnLayout {
                anchors.fill: parent
                anchors.margins: 10
                spacing: 8

                Text {
                    text: "HOURLY FORECAST"
                    font.pixelSize: 10
                    font.bold: true
                    color: Theme.textSecondary
                }

                RowLayout {
                    Layout.fillWidth: true
                    Layout.fillHeight: true
                    spacing: 5

                    Repeater {
                        model: (root.w && root.w.hourly) ? root.w.hourly : []
                        delegate: StyledRect {
                            required property var modelData
                            Layout.fillWidth: true
                            Layout.fillHeight: true
                            radius: 9
                            color: Qt.rgba(Theme.surfaceContainerHigh.r, Theme.surfaceContainerHigh.g, Theme.surfaceContainerHigh.b, 0.72)

                            Column {
                                anchors.centerIn: parent
                                spacing: 5
                                Text {
                                    anchors.horizontalCenter: parent.horizontalCenter
                                    text: modelData.time_hm
                                    font.pixelSize: 10
                                    color: Theme.textSecondary
                                }
                                WeatherIcon {
                                    anchors.horizontalCenter: parent.horizontalCenter
                                    kind: modelData.icon_kind || "cloudy"
                                    size: 18
                                    color: Theme.accent
                                }
                                Text {
                                    anchors.horizontalCenter: parent.horizontalCenter
                                    text: modelData.temp_c + "°"
                                    font.pixelSize: 12
                                    font.bold: true
                                    color: Theme.textPrimary
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

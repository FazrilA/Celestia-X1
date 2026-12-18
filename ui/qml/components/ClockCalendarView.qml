import QtQuick
import QtQuick.Layouts
import CelestiaUI

// Clock, Indonesian Holiday Calendar (Tanggal Merah), Persistent Event/Reminder Editor & Focus Timer.
// Scroll Up -> Next Month, Scroll Down -> Previous Month.
Item {
    id: root

    property bool compact: true
    property int calYear: new Date().getFullYear()
    property int calMonth: new Date().getMonth()
    property string selectedDateStr: formatDateKey(new Date().getFullYear(), new Date().getMonth(), new Date().getDate())
    readonly property int configuredFocusMinutes: {
        const minutes = Core.presentationConfig?.focus_minutes
        return Number.isInteger(minutes) && minutes >= 1 && minutes <= 180 ? minutes : 25
    }
    property int focusMinutes: 25
    property int focusSeconds: focusMinutes * 60
    property bool focusRunning: false
    property double lastMonthWheelMs: 0
    property bool timePickerOpen: false
    property bool eventTimeEnabled: false
    property int pickedHour24: 9
    property int pickedMinute: 0

    onConfiguredFocusMinutesChanged: focusMinutes = configuredFocusMinutes
    onFocusMinutesChanged: {
        durationInput.text = focusMinutes
        if (!focusRunning) focusSeconds = focusMinutes * 60
    }

    function pad2(n) { return n < 10 ? ("0" + n) : ("" + n) }

    function formatDateKey(y, m0, d) {
        return y + "-" + pad2(m0 + 1) + "-" + pad2(d)
    }

    // Indonesian National Holidays (Hari Libur Nasional / Tanggal Merah)
    function holidayNameFor(y, m0, d) {
        const mmdd = pad2(m0 + 1) + "-" + pad2(d)
        const ymd = y + "-" + mmdd
        const fixed = {
            "01-01": "Tahun Baru Masehi",
            "05-01": "Hari Buruh Internasional",
            "06-01": "Hari Lahir Pancasila",
            "08-17": "Hari Kemerdekaan RI",
            "12-25": "Hari Raya Natal"
        }
        if (fixed[mmdd]) return fixed[mmdd]

        const dated = {
            // 2025
            "2025-01-27": "Isra Mikraj Nabi Muhammad SAW",
            "2025-01-29": "Tahun Baru Imlek",
            "2025-03-29": "Hari Suci Nyepi",
            "2025-03-31": "Hari Raya Idul Fitri",
            "2025-04-01": "Hari Raya Idul Fitri",
            "2025-04-18": "Wafat Yesus Kristus",
            "2025-05-12": "Hari Raya Waisak",
            "2025-05-29": "Kenaikan Yesus Kristus",
            "2025-06-06": "Hari Raya Idul Adha",
            "2025-06-27": "Tahun Baru Islam 1447 H",
            "2025-09-05": "Maulid Nabi Muhammad SAW",
            // 2026
            "2026-01-16": "Isra Mikraj Nabi Muhammad SAW",
            "2026-02-17": "Tahun Baru Imlek 2577",
            "2026-03-19": "Hari Suci Nyepi",
            "2026-03-21": "Hari Raya Idul Fitri 1447 H",
            "2026-03-22": "Hari Raya Idul Fitri 1447 H",
            "2026-04-03": "Wafat Yesus Kristus",
            "2026-04-05": "Kebangkitan Yesus Kristus",
            "2026-05-14": "Kenaikan Yesus Kristus",
            "2026-05-27": "Hari Raya Idul Adha 1447 H",
            "2026-05-31": "Hari Raya Waisak 2570 BE",
            "2026-06-16": "Tahun Baru Islam 1448 H",
            "2026-08-25": "Maulid Nabi Muhammad SAW",
            // 2027
            "2027-01-05": "Isra Mikraj Nabi Muhammad SAW",
            "2027-02-06": "Tahun Baru Imlek 2578",
            "2027-03-09": "Hari Suci Nyepi",
            "2027-03-10": "Hari Raya Idul Fitri 1448 H",
            "2027-03-11": "Hari Raya Idul Fitri 1448 H",
            "2027-03-26": "Wafat Yesus Kristus",
            "2027-05-06": "Kenaikan Yesus Kristus",
            "2027-05-17": "Hari Raya Idul Adha 1448 H",
            "2027-05-20": "Hari Raya Waisak",
            "2027-06-06": "Tahun Baru Islam 1449 H",
            "2027-08-15": "Maulid Nabi Muhammad SAW"
        }
        return dated[ymd] || ""
    }

    function eventsForDate(dateKey, allEvents) {
        if (!allEvents) return []
        let list = []
        for (let i = 0; i < allEvents.length; ++i) {
            if (allEvents[i].date === dateKey) {
                list.push(allEvents[i])
            }
        }
        return list
    }

    function hasEventOnDate(dateKey, allEvents) {
        if (!allEvents) return false
        for (let i = 0; i < allEvents.length; ++i) {
            if (allEvents[i].date === dateKey) return true
        }
        return false
    }

    function stepMonth(delta) {
        if (delta > 0) {
            if (calMonth === 11) { calMonth = 0; calYear += 1 }
            else { calMonth += 1 }
        } else if (delta < 0) {
            if (calMonth === 0) { calMonth = 11; calYear -= 1 }
            else { calMonth -= 1 }
        }
    }

    function jumpToToday() {
        const now = new Date()
        calYear = now.getFullYear()
        calMonth = now.getMonth()
        selectedDateStr = formatDateKey(calYear, calMonth, now.getDate())
    }

    readonly property bool isViewingCurrentMonth: {
        const now = new Date()
        return calYear === now.getFullYear() && calMonth === now.getMonth()
    }

    readonly property string selectedHoliday: {
        const parts = selectedDateStr.split("-")
        if (parts.length !== 3) return ""
        return holidayNameFor(parseInt(parts[0]), parseInt(parts[1]) - 1, parseInt(parts[2]))
    }

    readonly property var selectedEvents: eventsForDate(selectedDateStr, Core.calendarEvents)

    function calendarCells(year, month, allEvents) {
        const firstDay = new Date(year, month, 1).getDay()
        const daysInMonth = new Date(year, month + 1, 0).getDate()
        const today = new Date()
        const isCurrentMonth = (today.getFullYear() === year && today.getMonth() === month)
        let cells = []
        for (let i = 0; i < firstDay; i++) {
            cells.push({ label: "", dateKey: "", isToday: false, isHoliday: false, hasEvent: false })
        }
        for (let d = 1; d <= daysInMonth; d++) {
            const dow = (firstDay + d - 1) % 7
            const dk = formatDateKey(year, month, d)
            const hol = holidayNameFor(year, month, d)
            cells.push({
                label: "" + d,
                dateKey: dk,
                isToday: isCurrentMonth && d === today.getDate(),
                isHoliday: (dow === 0) || (hol.length > 0),
                hasEvent: hasEventOnDate(dk, allEvents)
            })
        }
        return cells
    }

    function monthTitle(year, month) {
        const names = ["January", "February", "March", "April", "May", "June",
                       "July", "August", "September", "October", "November", "December"]
        return names[month] + " " + year
    }

    function formatFocusTime(secs) {
        const m = Math.floor(secs / 60)
        const s = secs % 60
        return (m < 10 ? "0" : "") + m + ":" + (s < 10 ? "0" : "") + s
    }

    function formatTimeDisplay(h24, m, use12h) {
        if (use12h) {
            const ampm = h24 >= 12 ? "PM" : "AM"
            const h12 = (h24 % 12) === 0 ? 12 : (h24 % 12)
            return pad2(h12) + ":" + pad2(m) + " " + ampm
        }
        return pad2(h24) + ":" + pad2(m)
    }

    function formatStoredTime(hm, use12h) {
        if (!hm || hm.length === 0) return ""
        const parts = hm.split(":")
        if (parts.length !== 2) return hm
        const h = parseInt(parts[0], 10)
        const m = parseInt(parts[1], 10)
        if (isNaN(h) || isNaN(m)) return hm
        return formatTimeDisplay(h, m, use12h)
    }

    function toggleTimePicker() {
        if (!timePickerOpen && !eventTimeEnabled) {
            const now = new Date()
            let m = Math.ceil((now.getMinutes() + 1) / 5) * 5
            let h = now.getHours()
            if (m >= 60) { m = 0; h = (h + 1) % 24 }
            pickedHour24 = h
            pickedMinute = m
            eventTimeEnabled = true
        }
        timePickerOpen = !timePickerOpen
    }

    function stepPickedHour(delta) {
        eventTimeEnabled = true
        if (Core.timeFormat12h) {
            const pm = pickedHour24 >= 12
            let h12 = (pickedHour24 % 12) + delta
            while (h12 < 0) h12 += 12
            h12 = h12 % 12
            pickedHour24 = (pm ? 12 : 0) + h12
        } else {
            pickedHour24 = (pickedHour24 + delta + 24) % 24
        }
    }

    function stepPickedMinute(delta) {
        eventTimeEnabled = true
        let total = pickedMinute + delta
        while (total < 0) total += 60
        pickedMinute = total % 60
    }

    function saveNewEvent() {
        const t = eventInput.text.trim()
        if (t.length === 0) return
        const hm = eventTimeEnabled ? (pad2(pickedHour24) + ":" + pad2(pickedMinute)) : ""
        Core.addCalendarEvent(selectedDateStr, t, hm)
        eventInput.text = ""
        eventTimeEnabled = false
        timePickerOpen = false
    }

    Timer {
        interval: 1000
        repeat: true
        running: root.focusRunning
        onTriggered: {
            root.focusSeconds = Math.max(0, root.focusSeconds - 1)
            if (root.focusSeconds === 0) root.focusRunning = false
        }
    }

    ColumnLayout {
        anchors.fill: parent
        spacing: 8

        // 1. Live Digital Clock + Compact Focus Timer
        StyledRect {
            Layout.fillWidth: true
            Layout.preferredHeight: 68
            radius: Theme.radiusSmall
            color: Qt.rgba(Theme.surfaceContainer.r, Theme.surfaceContainer.g, Theme.surfaceContainer.b, 0.84)
            border.width: 1
            border.color: Qt.rgba(Theme.outline.r, Theme.outline.g, Theme.outline.b, 0.35)

            RowLayout {
                anchors.fill: parent
                anchors.leftMargin: 12
                anchors.rightMargin: 10
                spacing: 8

                StyledRect {
                    Layout.fillWidth: true
                    Layout.fillHeight: true
                    Layout.topMargin: 4
                    Layout.bottomMargin: 4
                    radius: 8
                    color: clockLinkMa.containsMouse
                           ? Qt.rgba(Theme.surfaceContainerHigh.r, Theme.surfaceContainerHigh.g, Theme.surfaceContainerHigh.b, 0.72)
                           : "transparent"

                    Column {
                        anchors.verticalCenter: parent.verticalCenter
                        anchors.left: parent.left
                        anchors.right: parent.right
                        anchors.leftMargin: 4
                        anchors.rightMargin: 4
                        spacing: 1
                        Row {
                            spacing: 4
                            Text { text: Core.timeHm; font.pixelSize: 28; font.bold: true; color: Theme.textPrimary }
                            Text {
                                anchors.baseline: parent.children[0].baseline
                                text: Core.timeSec + (Core.timeAmPm.length > 0 ? (" " + Core.timeAmPm) : "")
                                font.pixelSize: 13
                                font.bold: true
                                color: Theme.accent
                            }
                        }
                        Text { width: parent.width; text: Core.dateFull; elide: Text.ElideRight; font.pixelSize: 10; color: Theme.textSecondary }
                    }

                    MouseArea {
                        id: clockLinkMa
                        anchors.fill: parent
                        hoverEnabled: true
                        cursorShape: Qt.PointingHandCursor
                        onClicked: Core.openSystemSettings("ms-settings:dateandtime")
                    }
                }

                // Inline Pomodoro Focus pill
                Column {
                    spacing: 2
                    RowLayout {
                        spacing: 4
                        StyledRect {
                            Layout.preferredWidth: 36
                            Layout.preferredHeight: 22
                            radius: 6
                            color: Theme.surfaceContainerHigh
                            border.width: durationInput.activeFocus ? 1 : 0
                            border.color: durationInput.acceptableInput ? Theme.accent : Theme.error
                            TextInput {
                                id: durationInput
                                anchors.fill: parent
                                horizontalAlignment: TextInput.AlignHCenter
                                verticalAlignment: TextInput.AlignVCenter
                                font.pixelSize: 11
                                color: acceptableInput ? Theme.textPrimary : Theme.error
                                selectionColor: Theme.accent
                                selectedTextColor: Theme.textOnAccent
                                Accessible.name: "Focus duration in minutes, 1 to 180"
                                enabled: !root.focusRunning
                                inputMethodHints: Qt.ImhDigitsOnly
                                validator: IntValidator { bottom: 1; top: 180; locale: "C" }
                                text: String(root.focusMinutes)
                                onAccepted: focus = false
                                onActiveFocusChanged: {
                                    if (activeFocus) selectAll()
                                    else commit()
                                }
                                function commit() {
                                    if (!acceptableInput || !/^\d+$/.test(text)) {
                                        text = root.focusMinutes
                                        return false
                                    }
                                    const minutes = Number(text)
                                    if (minutes !== root.focusMinutes) {
                                        root.focusMinutes = minutes
                                        Core.updatePresentationConfig({ focus_minutes: minutes })
                                    }
                                    return true
                                }
                            }
                        }
                        Text { text: "min"; font.pixelSize: 10; color: Theme.textSecondary }
                        Text {
                            Layout.preferredWidth: 54
                            horizontalAlignment: Text.AlignRight
                            text: root.formatFocusTime(root.focusSeconds)
                            font.pixelSize: 13
                            font.bold: true
                            color: root.focusRunning ? Theme.accent : Theme.textPrimary
                        }
                    }
                    Row {
                        anchors.horizontalCenter: parent.horizontalCenter
                        spacing: 4
                        StyledRect {
                            width: 46; height: 22; radius: 6
                            color: Theme.accent
                            Text { anchors.centerIn: parent; text: root.focusRunning ? "Pause" : "Focus"; font.pixelSize: 9; font.bold: true; color: Theme.textOnAccent }
                            MouseArea {
                                anchors.fill: parent
                                cursorShape: Qt.PointingHandCursor
                                onClicked: {
                                    if (!root.focusRunning && !durationInput.commit()) return
                                    if (root.focusSeconds === 0) root.focusSeconds = root.focusMinutes * 60
                                    root.focusRunning = !root.focusRunning
                                }
                            }
                        }
                        StyledRect {
                            width: 22; height: 22; radius: 6
                            color: Theme.surfaceContainerHigh
                            FluentIcon { anchors.centerIn: parent; glyph: "\uE72C"; size: 10; color: Theme.textPrimary }
                            MouseArea {
                                anchors.fill: parent
                                cursorShape: Qt.PointingHandCursor
                                onClicked: {
                                    durationInput.commit()
                                    root.focusRunning = false
                                    root.focusSeconds = root.focusMinutes * 60
                                }
                            }
                        }
                    }
                }
            }
        }

        // 2. Interactive Monthly Calendar Grid (Scroll UP = Next Month, Scroll DOWN = Previous Month)
        StyledRect {
            Layout.fillWidth: true
            Layout.preferredHeight: 244
            radius: Theme.radiusSmall
            color: Qt.rgba(Theme.surfaceContainer.r, Theme.surfaceContainer.g, Theme.surfaceContainer.b, 0.84)
            border.width: 1
            border.color: Qt.rgba(Theme.outline.r, Theme.outline.g, Theme.outline.b, 0.35)

            WheelHandler {
                onWheel: function(event) {
                    const dy = event.angleDelta.y
                    if (dy === 0) return
                    const now = Date.now()
                    if (now - root.lastMonthWheelMs < 140) return
                    root.lastMonthWheelMs = now
                    // Scroll UP -> Next Month (+1), Scroll DOWN -> Previous Month (-1)
                    root.stepMonth(dy > 0 ? 1 : -1)
                }
            }

            ColumnLayout {
                anchors.fill: parent
                anchors.leftMargin: 12
                anchors.rightMargin: 12
                anchors.topMargin: 10
                anchors.bottomMargin: 14
                spacing: 6

                RowLayout {
                    Layout.fillWidth: true
                    spacing: 6
                    Text {
                        Layout.fillWidth: true
                        text: root.monthTitle(root.calYear, root.calMonth)
                        font.pixelSize: 13
                        font.bold: true
                        color: Theme.textPrimary
                    }

                    StyledRect {
                        visible: !root.isViewingCurrentMonth
                        Layout.preferredWidth: 46; Layout.preferredHeight: 24; radius: 7
                        color: Theme.accent
                        Text { anchors.centerIn: parent; text: "Today"; font.pixelSize: 10; font.bold: true; color: Theme.textOnAccent }
                        MouseArea { anchors.fill: parent; cursorShape: Qt.PointingHandCursor; onClicked: root.jumpToToday() }
                    }

                    StyledRect {
                        Layout.preferredWidth: 24; Layout.preferredHeight: 24; radius: 6
                        color: Theme.surfaceContainerHigh
                        FluentIcon { anchors.centerIn: parent; glyph: "\uE76B"; size: 10; color: Theme.textPrimary }
                        MouseArea { anchors.fill: parent; cursorShape: Qt.PointingHandCursor; onClicked: root.stepMonth(-1) }
                    }

                    StyledRect {
                        Layout.preferredWidth: 24; Layout.preferredHeight: 24; radius: 6
                        color: Theme.surfaceContainerHigh
                        FluentIcon { anchors.centerIn: parent; glyph: "\uE76C"; size: 10; color: Theme.textPrimary }
                        MouseArea { anchors.fill: parent; cursorShape: Qt.PointingHandCursor; onClicked: root.stepMonth(1) }
                    }
                }

                GridLayout {
                    objectName: "calendarGrid"
                    Layout.fillWidth: true
                    columns: 7
                    uniformCellWidths: true
                    rowSpacing: 3
                    columnSpacing: 3

                    Repeater {
                        model: ["Su", "Mo", "Tu", "We", "Th", "Fr", "Sa"]
                        delegate: Text {
                            required property string modelData
                            required property int index
                            Layout.fillWidth: true
                            horizontalAlignment: Text.AlignHCenter
                            text: modelData
                            font.pixelSize: 10
                            font.bold: true
                            color: index === 0 ? Theme.error : Theme.textSecondary
                        }
                    }

                    Repeater {
                        model: root.calendarCells(root.calYear, root.calMonth, Core.calendarEvents)
                        delegate: StyledRect {
                            required property var modelData
                            readonly property bool isSelected: modelData.dateKey.length > 0 && modelData.dateKey === root.selectedDateStr

                            Layout.fillWidth: true
                            Layout.preferredHeight: 26
                            radius: 7
                            color: modelData.isToday
                                   ? Theme.accent
                                   : (isSelected
                                      ? Qt.rgba(Theme.accent.r, Theme.accent.g, Theme.accent.b, 0.25)
                                      : (dayMa.containsMouse && modelData.dateKey.length > 0 ? Theme.surfaceContainerHigh : "transparent"))
                            border.width: isSelected && !modelData.isToday ? 1 : 0
                            border.color: Theme.accent

                            Text {
                                id: dayLabel
                                TextMetrics { id: digits; font: dayLabel.font; text: dayLabel.text }
                                x: (parent.width - digits.tightBoundingRect.width) / 2 - digits.tightBoundingRect.x
                                anchors.verticalCenter: parent.verticalCenter
                                anchors.verticalCenterOffset: modelData.hasEvent ? -2 : 0
                                text: modelData.label
                                font.pixelSize: 11
                                font.bold: modelData.isToday || modelData.isHoliday || isSelected
                                color: modelData.isToday
                                       ? Theme.textOnAccent
                                       : (modelData.isHoliday ? Theme.error : Theme.textPrimary)
                            }

                            // Small dot indicator when this date has saved events/reminders
                            Rectangle {
                                visible: modelData.hasEvent
                                anchors.horizontalCenter: parent.horizontalCenter
                                anchors.bottom: parent.bottom
                                anchors.bottomMargin: 2
                                width: 4
                                height: 4
                                radius: 2
                                color: modelData.isToday ? Theme.textOnAccent : Theme.accent
                            }

                            MouseArea {
                                id: dayMa
                                anchors.fill: parent
                                enabled: modelData.dateKey.length > 0
                                hoverEnabled: true
                                cursorShape: enabled ? Qt.PointingHandCursor : Qt.ArrowCursor
                                onClicked: root.selectedDateStr = modelData.dateKey
                            }
                        }
                    }
                }
            }
        }

        // 3. Selected Date Holiday Banner + Persistent Reminders / Events Panel
        StyledRect {
            Layout.fillWidth: true
            Layout.fillHeight: true
            radius: Theme.radiusSmall
            color: Qt.rgba(Theme.surfaceContainer.r, Theme.surfaceContainer.g, Theme.surfaceContainer.b, 0.84)
            border.width: 1
            border.color: Qt.rgba(Theme.outline.r, Theme.outline.g, Theme.outline.b, 0.35)

            ColumnLayout {
                anchors.fill: parent
                anchors.margins: 10
                spacing: 6

                RowLayout {
                    Layout.fillWidth: true
                    spacing: 6
                    FluentIcon { glyph: "\uE787"; size: 12; color: root.selectedHoliday.length > 0 ? Theme.error : Theme.accent }
                    Text {
                        text: root.selectedDateStr
                        font.pixelSize: 11
                        font.bold: true
                        color: Theme.textPrimary
                    }
                    Text {
                        Layout.fillWidth: true
                        visible: root.selectedHoliday.length > 0
                        text: "• " + root.selectedHoliday
                        font.pixelSize: 10
                        font.bold: true
                        color: Theme.error
                        elide: Text.ElideRight
                    }
                }

                // Inline Add Reminder / Event Row
                RowLayout {
                    Layout.fillWidth: true
                    spacing: 6

                    StyledRect {
                        Layout.fillWidth: true
                        Layout.preferredHeight: 28
                        radius: 7
                        color: Theme.surfaceContainerHigh
                        border.width: eventInput.activeFocus ? 1 : 0
                        border.color: Theme.accent

                        TextInput {
                            id: eventInput
                            anchors.fill: parent
                            anchors.leftMargin: 8
                            anchors.rightMargin: 8
                            verticalAlignment: TextInput.AlignVCenter
                            color: Theme.textPrimary
                            selectionColor: Theme.accent
                            selectedTextColor: Theme.textOnAccent
                            font.pixelSize: 11
                            clip: true
                            Keys.onReturnPressed: root.saveNewEvent()
                            Keys.onEnterPressed: root.saveNewEvent()

                            Text {
                                anchors.verticalCenter: parent.verticalCenter
                                text: "Add reminder for this date..."
                                color: Theme.textSecondary
                                opacity: 0.65
                                font.pixelSize: 11
                                visible: eventInput.text.length === 0
                            }
                        }
                    }

                    StyledRect {
                        Layout.preferredWidth: timePillRow.implicitWidth + 14
                        Layout.preferredHeight: 28
                        radius: 7
                        color: root.eventTimeEnabled || root.timePickerOpen
                               ? Qt.rgba(Theme.accent.r, Theme.accent.g, Theme.accent.b, 0.22)
                               : Theme.surfaceContainerHigh
                        border.width: root.timePickerOpen ? 1 : 0
                        border.color: Theme.accent

                        Row {
                            id: timePillRow
                            anchors.centerIn: parent
                            spacing: 4
                            FluentIcon {
                                anchors.verticalCenter: parent.verticalCenter
                                glyph: "\uE823"
                                size: 10
                                color: root.eventTimeEnabled ? Theme.accent : Theme.textSecondary
                            }
                            Text {
                                anchors.verticalCenter: parent.verticalCenter
                                text: root.eventTimeEnabled
                                      ? root.formatTimeDisplay(root.pickedHour24, root.pickedMinute, Core.timeFormat12h)
                                      : "Time"
                                font.pixelSize: 10
                                font.bold: root.eventTimeEnabled
                                color: root.eventTimeEnabled ? Theme.accent : Theme.textSecondary
                            }
                        }

                        MouseArea {
                            anchors.fill: parent
                            cursorShape: Qt.PointingHandCursor
                            onClicked: root.toggleTimePicker()
                        }
                    }

                    StyledRect {
                        Layout.preferredWidth: 28
                        Layout.preferredHeight: 28
                        radius: 7
                        color: Theme.accent
                        FluentIcon { anchors.centerIn: parent; glyph: "\uE710"; size: 11; color: Theme.textOnAccent }
                        MouseArea { anchors.fill: parent; cursorShape: Qt.PointingHandCursor; onClicked: root.saveNewEvent() }
                    }
                }

                // Inline Time Picker Strip (auto-syncs with Shell 12H/24H format, wheel + steppers)
                StyledRect {
                    visible: root.timePickerOpen
                    Layout.fillWidth: true
                    Layout.preferredHeight: 34
                    radius: 7
                    color: Qt.rgba(Theme.surfaceContainerHigh.r, Theme.surfaceContainerHigh.g, Theme.surfaceContainerHigh.b, 0.85)
                    border.width: 1
                    border.color: Qt.rgba(Theme.accent.r, Theme.accent.g, Theme.accent.b, 0.40)

                    RowLayout {
                        anchors.fill: parent
                        anchors.leftMargin: 8
                        anchors.rightMargin: 6
                        spacing: 4

                        // Hour stepper (scroll wheel = ±1h)
                        StyledRect {
                            Layout.preferredWidth: 22; Layout.preferredHeight: 22; radius: 5
                            color: Theme.surfaceContainer
                            Text { anchors.centerIn: parent; text: "-"; font.bold: true; color: Theme.textPrimary }
                            MouseArea { anchors.fill: parent; cursorShape: Qt.PointingHandCursor; onClicked: root.stepPickedHour(-1) }
                        }
                        StyledRect {
                            Layout.preferredWidth: 30; Layout.preferredHeight: 22; radius: 5
                            color: Qt.rgba(Theme.accent.r, Theme.accent.g, Theme.accent.b, 0.18)
                            Text {
                                anchors.centerIn: parent
                                text: Core.timeFormat12h
                                      ? root.pad2((root.pickedHour24 % 12) === 0 ? 12 : (root.pickedHour24 % 12))
                                      : root.pad2(root.pickedHour24)
                                font.pixelSize: 11; font.bold: true; color: Theme.accent
                            }
                            WheelHandler {
                                onWheel: function(e) { if (e.angleDelta.y !== 0) root.stepPickedHour(e.angleDelta.y > 0 ? 1 : -1) }
                            }
                        }
                        StyledRect {
                            Layout.preferredWidth: 22; Layout.preferredHeight: 22; radius: 5
                            color: Theme.surfaceContainer
                            Text { anchors.centerIn: parent; text: "+"; font.bold: true; color: Theme.textPrimary }
                            MouseArea { anchors.fill: parent; cursorShape: Qt.PointingHandCursor; onClicked: root.stepPickedHour(1) }
                        }

                        Text { text: ":"; font.pixelSize: 12; font.bold: true; color: Theme.textSecondary }

                        // Minute stepper (click = ±5m, scroll wheel = ±1m)
                        StyledRect {
                            Layout.preferredWidth: 22; Layout.preferredHeight: 22; radius: 5
                            color: Theme.surfaceContainer
                            Text { anchors.centerIn: parent; text: "-"; font.bold: true; color: Theme.textPrimary }
                            MouseArea { anchors.fill: parent; cursorShape: Qt.PointingHandCursor; onClicked: root.stepPickedMinute(-5) }
                        }
                        StyledRect {
                            Layout.preferredWidth: 30; Layout.preferredHeight: 22; radius: 5
                            color: Qt.rgba(Theme.accent.r, Theme.accent.g, Theme.accent.b, 0.18)
                            Text {
                                anchors.centerIn: parent
                                text: root.pad2(root.pickedMinute)
                                font.pixelSize: 11; font.bold: true; color: Theme.accent
                            }
                            WheelHandler {
                                onWheel: function(e) { if (e.angleDelta.y !== 0) root.stepPickedMinute(e.angleDelta.y > 0 ? 1 : -1) }
                            }
                        }
                        StyledRect {
                            Layout.preferredWidth: 22; Layout.preferredHeight: 22; radius: 5
                            color: Theme.surfaceContainer
                            Text { anchors.centerIn: parent; text: "+"; font.bold: true; color: Theme.textPrimary }
                            MouseArea { anchors.fill: parent; cursorShape: Qt.PointingHandCursor; onClicked: root.stepPickedMinute(5) }
                        }

                        // AM / PM toggle (auto-shown when Shell is in 12H mode)
                        StyledRect {
                            visible: Core.timeFormat12h
                            Layout.preferredWidth: 36; Layout.preferredHeight: 22; radius: 5
                            color: Theme.accent
                            Text {
                                anchors.centerIn: parent
                                text: root.pickedHour24 >= 12 ? "PM" : "AM"
                                font.pixelSize: 10; font.bold: true; color: Theme.textOnAccent
                            }
                            MouseArea {
                                anchors.fill: parent; cursorShape: Qt.PointingHandCursor
                                onClicked: {
                                    root.eventTimeEnabled = true
                                    root.pickedHour24 = (root.pickedHour24 + 12) % 24
                                }
                            }
                        }

                        Item { Layout.fillWidth: true }

                        StyledRect {
                            Layout.preferredWidth: 42; Layout.preferredHeight: 22; radius: 5
                            color: Theme.surfaceContainer
                            Text { anchors.centerIn: parent; text: "Clear"; font.pixelSize: 9; color: Theme.textSecondary }
                            MouseArea {
                                anchors.fill: parent; cursorShape: Qt.PointingHandCursor
                                onClicked: { root.eventTimeEnabled = false; root.timePickerOpen = false }
                            }
                        }
                    }
                }

                // Saved Events List for Selected Date
                ListView {
                    Layout.fillWidth: true
                    Layout.fillHeight: true
                    clip: true
                    spacing: 4
                    model: root.selectedEvents

                    Text {
                        anchors.centerIn: parent
                        visible: parent.count === 0
                        text: root.selectedHoliday.length > 0 ? "Hari Libur Nasional" : "No reminders for this date"
                        font.pixelSize: 11
                        color: Theme.textSecondary
                    }

                    delegate: StyledRect {
                        required property var modelData
                        width: ListView.view.width
                        height: 26
                        radius: 6
                        color: Qt.rgba(Theme.surfaceContainerHigh.r, Theme.surfaceContainerHigh.g, Theme.surfaceContainerHigh.b, 0.72)

                        RowLayout {
                            anchors.fill: parent
                            anchors.leftMargin: 8
                            anchors.rightMargin: 6
                            spacing: 6
                            Rectangle { width: 4; height: 12; radius: 2; color: Theme.accent }
                            StyledRect {
                                visible: !!(modelData.time_hm && modelData.time_hm.length > 0)
                                Layout.preferredWidth: evTimeTxt.implicitWidth + 10
                                Layout.preferredHeight: 18
                                radius: 5
                                color: Qt.rgba(Theme.accent.r, Theme.accent.g, Theme.accent.b, 0.22)
                                Text {
                                    id: evTimeTxt
                                    anchors.centerIn: parent
                                    text: root.formatStoredTime(modelData.time_hm, Core.timeFormat12h)
                                    font.pixelSize: 9
                                    font.bold: true
                                    color: Theme.accent
                                }
                            }
                            Text {
                                Layout.fillWidth: true
                                text: modelData.title
                                font.pixelSize: 11
                                color: Theme.textPrimary
                                elide: Text.ElideRight
                            }
                            FluentIcon {
                                glyph: "\uE711"
                                size: 9
                                color: Theme.textSecondary
                                MouseArea {
                                    anchors.fill: parent
                                    anchors.margins: -4
                                    cursorShape: Qt.PointingHandCursor
                                    onClicked: Core.deleteCalendarEvent(modelData.id)
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

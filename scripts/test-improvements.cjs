const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const vm = require('node:vm');
const { test } = require('node:test');

const root = path.join(__dirname, '..');
const read = relative => fs.readFileSync(path.join(root, relative), 'utf8');

test('battery glyphs use a filled Segoe Fluent level at every threshold', () => {
    const context = vm.createContext({});
    vm.runInContext(
        read('ui/qml/components/BatteryGlyph.js').replace(/^\.pragma library\s*/, ''),
        context
    );
    assert.equal(context.glyph(80, false), '\uEBA8');
    assert.equal(context.glyph(80, true), '\uEBB3');
    assert.equal(context.glyph(100, false), '\uEBAA');
    assert.equal(context.glyph(0, false), '\uEBA0');
    assert.equal(context.glyph(100, true), '\uEBB5');
});

test('bar tooltips are registered and running apps expose their title', () => {
    const bar = read('ui/qml/modules/LeftBarWindow.qml');
    assert.match(bar, /registerShellLayer\(trayTooltipWin, screenName, "tooltip"\)/);
    assert.doesNotMatch(bar, /onEntered: \{[\s\S]*model\.title \|\| model\.exe_name/);
    assert.match(bar, /maximumLineCount: 2/);
    assert.match(bar, /maximumLineCount: 3/);
});

test('tooltip hugs horizontal bars and dodges notifications on the monitor', () => {
    const bar = read('ui/qml/modules/LeftBarWindow.qml');
    const main = read('ui/qml/Main.qml');
    const notif = read('ui/qml/modules/TopRightNotifWindow.qml');
    // Card-anchored offsets use the same 6px gap on all four bar edges (no transparent window slack).
    assert.match(bar, /function baseCardY\(\)[\s\S]*barLocalY \+ barWin\.height \+ gap[\s\S]*barLocalY - ch - gap/);
    assert.match(bar, /function baseCardX\(\)[\s\S]*barLocalX - cw - gap[\s\S]*barLocalX \+ barWin\.width - cw - 10/);
    assert.match(bar, /SurfaceLayout\.avoid\(base, obstacles, bounds, 8\)/);
    assert.match(bar, /x: Math\.round\(originX \+ avoidedCard\.x\)/);
    // Notification dodges the active tooltip base; tooltips avoid the resolved notification rect.
    assert.match(main, /notificationRect: \(topRightNotif && topRightNotif\.visible && topRightNotif\.visualWidth > 0\)/);
    assert.match(main, /targetRects: root\.drawerRects\(true\)\.concat\(root\.tooltipObstacle\)/);
    assert.match(main, /readonly property var tooltipObstacle/);
    assert.match(main, /avoidRects: root\.notificationRect/);
});

test('dashboard closes on a global click outside its window', () => {
    const main = read('ui/qml/Main.qml');
    const surface = read('ui/src/win_surface.cpp');
    assert.match(main, /onOutsideMousePressed\(x, y\)[\s\S]*pointInsideWindow\(topDrawer, x, y\)/);
    assert.match(surface, /WH_MOUSE_LL/);
    assert.match(surface, /outsideMousePressed/);
});

test('launcher exposes Everything file mode and file actions', () => {
    const launcher = read('ui/qml/modules/BottomLauncherWindow.qml');
    const core = read('crates/core/src/lib.rs');
    const indexer = read('crates/core/src/launcher.rs');
    const client = read('ui/src/ipc_client.cpp');
    assert.match(launcher, /property bool fileSearchMode: false/);
    assert.match(launcher, /if \(!launcherWin\.fileSearchMode && text\.startsWith\("\/ "\)\)/);
    assert.match(launcher, /text = text\.substring\(2\)/);
    assert.match(launcher, /id: searchDebounceTimer\s+interval: 180[\s\S]*?Core\.searchApps\(launcherWin\.fileSearchMode/);
    assert.match(launcher, /onTextEdited:[\s\S]*?searchDebounceTimer\.restart\(\)/);
    assert.match(launcher, /else if \(launcherWin\.fileSearchMode && text\.length === 0\)/);
    assert.match(launcher, /Reveal in Explorer/);
    assert.match(launcher, /Copy Path/);
    assert.match(launcher, /Copy File/);
    assert.match(indexer, /start_file_search_worker[\s\S]*?std::thread::spawn/);
    assert.match(core, /if is_file_search_query\(&query\)[\s\S]*?file_search_tx\.send\(query\)/);
    assert.match(client, /if \(query != m_latestLauncherQuery\) return/);
});

test('dashboard media timelines all commit seek positions', () => {
    const drawer = read('ui/qml/modules/TopDrawerWindow.qml');
    assert.equal((drawer.match(/MediaSeekArea \{/g) || []).length, 4);
    assert.match(drawer, /drawerWin\.mediaSeekTargetMs = Math\.round\(drawerWin\.mediaSeekProgress \* Core\.mediaDurationMs\)/);
    assert.match(drawer, /Core\.mediaSeek\(drawerWin\.mediaSeekTargetMs\)/);
    assert.match(drawer, /function onMediaChanged\(\)[\s\S]*mediaSeekTargetMs/);
    assert.match(drawer, /Math\.abs\(Core\.mediaPositionMs - mediaSeekTargetMs\) <= 750/);
    assert.match(drawer, /interval: 2200/);
});

test('lyrics uses stable centering and native click-through setting', () => {
    const lyrics = read('ui/qml/modules/TopLyricsWindow.qml');
    const surface = read('ui/src/win_surface.cpp');
    const settings = read('ui/qml/components/SettingsView.qml');
    assert.match(lyrics, /Math\.ceil\(Math\.max\(pillRect\.targetWidth, geometryExpanded \? panelWidth : 0/);
    assert.match(lyrics, /setLyricsClickThrough/);
    assert.match(lyrics, /lyrics_offsets/);
    assert.match(lyrics, /hide_in_fullscreen/);
    assert.match(surface, /setLyricsClickThrough/);
    assert.match(surface, /configureShellWindow\(window, false, enabled\);\s+setLyricsLayerMode\(window, m_lyricsLayerMode, m_lyricsExpanded\)/);
    assert.match(settings, /text: "Click through"/);
    assert.match(settings, /lyrOffsetXSlider/);
});

test('desktop widget seek covers poster, solid M3 and vinyl', () => {
    const widget = read('ui/qml/modules/DesktopWidgetWindow.qml');
    assert.equal((widget.match(/MediaSeekArea \{/g) || []).length, 3);
    assert.match(widget, /mediaSeekTargetMs/);
    assert.match(widget, /widgetWin\.mediaSyncPosMs = Core\.mediaPositionMs\s+widgetWin\.mediaSyncClockMs = Date\.now\(\)/);
    assert.match(widget, /formatMmSs\(widgetWin\.mediaSeeking \? widgetWin\.mediaSeekTargetMs/);
});

test('settings moved out of Popups and Drawers', () => {
    const settings = read('ui/qml/components/SettingsView.qml');
    const presentation = read('ui/qml/components/PresentationSettingsView.qml');
    assert.match(settings, /text: "MEDIA TITLE MOTION"/);
    assert.match(settings, /text: "X1 DASHBOARD WIDGET"/);
    assert.match(settings, /text: "LYRICS PILL POSITION"/);
    assert.doesNotMatch(presentation, /MEDIA TITLE MOTION|X1 DASHBOARD WIDGET|LYRICS PILL/);
});

test('settings creates tabs on first visit and keeps them loaded', () => {
    const settings = read('ui/qml/components/SettingsView.qml');
    for (let tab = 0; tab <= 8; tab++) {
        assert.match(settings, new RegExp(`active: root\\.currentTab === ${tab} \\|\\| item !== null; (?:visible: root\\.currentTab === ${tab}; )?sourceComponent: tab${tab}Component`));
    }
    assert.match(settings, /function submitCoin\(\)[\s\S]*?coinInput\.text = ""/);
});

test('drawer backdrop follows hover animation geometry', () => {
    const main = read('ui/qml/Main.qml');
    assert.match(main, /drawerWidth: topDrawer\.visible \? topDrawer\.visualWidth : 0/);
    assert.match(main, /drawerHeight: topDrawer\.visible \? topDrawer\.visualHeight : 0/);
    assert.match(main, /leftPopoutWidth: leftPopout\.visible \? leftPopout\.visualWidth : 0/);
    assert.match(main, /launcherWidth: bottomLauncher\.visible \? bottomLauncher\.visualWidth : 0/);
    assert.match(main, /osdWidth: rightOsd\.visible && rightOsd\.surfaceOpen \? rightOsd\.visualWidth : 0/);
});

test('Task Manager minimize reads cached UI Automation capabilities', () => {
    const running = read('crates/core/src/running_apps.rs');
    assert.match(running, /fn minimize_task_manager[\s\S]*?run local Win32 guards BEFORE touching UIA/);
    assert.match(running, /static WORKER: OnceLock<Mutex<Option<mpsc::SyncSender/);
    assert.match(running, /tx\.try_send\(\(raw, identity\)\)/);
    assert.match(running, /task_manager_identity\(hwnd\) != Some\(id\)/);
    assert.match(running, /GetAncestor\(GetForegroundWindow\(\), GA_ROOTOWNER\) != hwnd/);
});

test('brightness wheel adjusts by one and folder actions stay valid', () => {
    const bar = read('ui/qml/modules/LeftBarWindow.qml');
    const controls = read('ui/qml/components/ControlCenterView.qml');
    const launcher = read('ui/qml/modules/BottomLauncherWindow.qml');
    const core = read('crates/core/src/launcher.rs');
    assert.match(bar, /Core\.setBrightness\(Math\.max\(0, Math\.min\(100, Core\.brightnessPercent \+ step\)\)\)/);
    assert.match(bar, /const step = wheel\.angleDelta\.y > 0 \? 1 : -1/);
    assert.match(controls, /from: 0; to: 100; wheelStep: 1\s+value: Core\.brightnessPercent/);
    assert.match(core, /is_file: !item\.is_folder/);
    assert.match(launcher, /StyledRect \{\s*visible: launcherWin\.contextApp && launcherWin\.contextApp\.is_file[\s\S]*?label: "Copy File"/);
});

test('crypto charts repaint only when crypto data changes', () => {
    const view = read('ui/qml/components/CryptoView.qml');
    const client = read('ui/src/ipc_client.hpp');
    const widget = read('ui/qml/modules/DesktopWidgetWindow.qml');
    const main = read('ui/src/main.cpp');
    assert.match(view, /function onCryptoChanged\(\)/);
    assert.doesNotMatch(view, /function onStateChanged\(\)/);
    assert.match(client, /Q_PROPERTY\(QVariantMap crypto READ crypto NOTIFY cryptoChanged\)/);
    assert.doesNotMatch(widget, /function onStateChanged\(\)\s*\{[^}]*repaintCanvases/);
    assert.doesNotMatch(main, /EmptyWorkingSet/);
});

test('notification activation does not toggle foreground apps', () => {
    const notifications = read('crates/core/src/notifications.rs');
    const running = read('crates/core/src/running_apps.rs');
    assert.match(notifications, /running_apps::activate_window\(target/);
    assert.match(running, /if toggle && !root_minimized && !popup_minimized/);
});

test('taskbar shutdown bounds the watchdog release wait', () => {
    const taskbar = read('crates/core/src/taskbar.rs');
    assert.match(taskbar, /deadline = std::time::Instant::now\(\) \+ std::time::Duration::from_millis\(750\)/);
    assert.match(taskbar, /match child\.try_wait\(\)/);
    assert.match(taskbar, /Watchdog did not exit after release[\s\S]*?child\.kill\(\)/);
});

test('IPC writes cancel stalled pipe operations and shutdown still cleans up', () => {
    const client = read('ui/src/ipc_client.cpp');
    assert.match(client, /constexpr DWORD kIpcWriteTimeoutMs = 250/);
    assert.match(client, /m_running\.store\(false\);/);
    assert.match(client, /WaitForSingleObject\(writeEvent, kIpcWriteTimeoutMs\)/);
    assert.match(client, /CancelIoEx\(m_pipe, &ov\)/);
    assert.doesNotMatch(client, /if \(!m_running\.exchange\(false\)\) \{\s*return;/);
});

test('lyrics and vinyl avoid edge clipping', () => {
    const lyrics = read('ui/qml/modules/TopLyricsWindow.qml');
    const widget = read('ui/qml/modules/DesktopWidgetWindow.qml');
    assert.match(lyrics, /property int winHoldW: neededWinW/);
    assert.match(lyrics, /id: winShrinkTimer/);
    assert.match(lyrics, /contentHeight: incomingText\.height/);
    assert.match(lyrics, /wrapMode: Text\.NoWrap/);
    assert.match(widget, /if \(mediaStyle === "vinyl"\) return 144/);
    assert.match(widget, /Layout\.alignment: Qt\.AlignHCenter[\s\S]*Layout\.bottomMargin: 4/);
});

test('X1 toggle ignores bar-originated outside-click close', () => {
    const main = read('ui/qml/Main.qml');
    assert.match(main, /!WinSurface\.pointInsideWindow\(leftBar, x, y\)/);
});

test('Desktop & Clock controls are mirrored in Desktop Widgets & SDK', () => {
    const widgets = read('ui/qml/components/WidgetsManagerView.qml');
    assert.match(widgets, /Core\.timeFormat12h/);
    assert.match(widgets, /Core\.clockSmoothAutoPlace/);
    assert.match(widgets, /Core\.clockAutoPlaceDurationMs/);
    assert.match(widgets, /Core\.clockAutoPlaceSensitivityPx/);
    assert.match(widgets, /Core\.clockAutoPlaceEasing/);
    assert.match(widgets, /anchors\.margins: 9/);
    assert.match(widgets, /Layout\.fillHeight: true/);
});

test('drawer animations keep their easing and immediate focus behavior', () => {
    const popout = read('ui/qml/modules/LeftPopoutWindow.qml');
    assert.match(popout, /Core\.setPopoutState\(true, section\)\s+WinSurface\.focusShellWindow\(popoutWin\)/);
    assert.match(popout, /id: gpuReleaseTimer[\s\S]*?Core\.lowMemoryRenderLoop[\s\S]*?releaseWindowResources\(popoutWin\)/);
    const drawer = read('ui/qml/modules/TopDrawerWindow.qml');
    assert.equal((drawer.match(/Behavior on visual(?:Width|Height) \{ NumberAnimation \{ duration: 210; easing\.type: Easing\.OutCubic \} \}/g) || []).length, 2);
    for (const f of ['LeftPopoutWindow', 'BottomLauncherWindow', 'LaunchpadWindow']) {
        assert.match(read(`ui/qml/modules/${f}.qml`), /NumberAnimation \{ duration: .*210 : 170.*Easing\.OutCubic \}/);
    }
});

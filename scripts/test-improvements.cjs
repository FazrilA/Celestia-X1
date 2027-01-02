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

test('Everything detail card is spaced and Backspace exits empty file mode', () => {
    const launcher = read('ui/qml/modules/BottomLauncherWindow.qml');
    assert.match(launcher, /spacing: launcherWin\.fileSearchMode \? 8 : 0/);
    assert.match(launcher, /visible: launcherWin\.fileSearchMode\s+Layout\.fillWidth: true\s+Layout\.fillHeight: true\s+radius: 12/);
    assert.match(launcher, /event\.key === Qt\.Key_Backspace && launcherWin\.fileSearchMode && text\.length === 0/);
});

test('running apps can open the move-to-desktop picker by drag and navigate it with keys', () => {
    const bar = read('ui/qml/modules/LeftBarWindow.qml');
    const main = read('ui/qml/Main.qml');
    const popout = read('ui/qml/modules/LeftPopoutWindow.qml');
    assert.match(bar, /barWin\.isWorkspaceDrop\(taskMa\.barPointer\)/);
    assert.match(bar, /workspaceDropItem\.mapToGlobal\(Qt\.point\(0, 0\)\)/);
    assert.match(bar, /barPointer = mapToGlobal\(Qt\.point\(mouse\.x, mouse\.y\)\)/);
    assert.match(bar, /barWin\.moveAppToDesktopRequested\(barWin\.pressedRunningKey, barWin\.workspaceAnchorCoord\(\)\)/);
    assert.match(main, /onMoveAppToDesktopRequested:[\s\S]*leftPopout\.openMoveApp\(groupKey, anchorCoord\)/);
    assert.match(popout, /Keys\.onDownPressed: moveDesktopPanel\.moveSelection\(1\)/);
    assert.match(popout, /Keys\.onReturnPressed: moveDesktopPanel\.chooseDesktop\(currentIndex\)/);
});

test('workspace hotkeys are configurable and listed in the Settings cheat sheet', () => {
    const config = read('crates/protocol/src/config.rs');
    const hotkey = read('crates/core/src/hotkey.rs');
    const core = read('crates/core/src/lib.rs');
    const settings = read('ui/qml/components/SettingsView.qml');
    const settingsWindow = read('ui/qml/modules/SettingsWindow.qml');
    const virtualDesktop = read('crates/core/src/virtual_desktop.rs');
    assert.doesNotMatch(config, /pub desktop_(previous|next): String/);
    assert.match(config, /move_window_to_9: "Win\+Ctrl\+9"/);
    assert.match(config, /normalize_workspace_shortcuts/);
    assert.match(hotkey, /"left" => vk = Some\(VK_LEFT\.0 as u32\)/);
    assert.match(hotkey, /"right" => vk = Some\(VK_RIGHT\.0 as u32\)/);
    assert.match(hotkey, /MOD_WIN\.0/);
    assert.match(hotkey, /move_hook_action/);
    assert.doesNotMatch(hotkey, /"desktop_(previous|next)",\s*\d+/);
    assert.match(hotkey, /pub fn move_window_target_index\(action: &str\)/);
    assert.match(core, /if let Some\(index\) = hotkey::move_window_target_index\(&action\)/);
    assert.match(core, /vd_ctrl\.move_group_to_index\(std::slice::from_ref\(window\), index\)/);
    assert.match(virtualDesktop, /MoveWindowToDesktop\(hwnd, &target\.id\)/);
    assert.match(virtualDesktop, /Could not confirm moving window/);
    assert.match(settings, /model: root\.globalShortcutItems/);
    assert.match(settings, /onActiveFocusChanged:\s*\{\s*if \(activeFocus\)\s*text = root\.hkCfg\[modelData\.key\] \|\| modelData\.def/);
    assert.doesNotMatch(settings, /action: "desktop_(previous|next)"/);
    assert.match(settings, /"Win\+Ctrl\+2"/);
    assert.match(settings, /id: cheatSheetLoader[\s\S]*?active: root\.currentTab === 11/);
    assert.match(settingsWindow, /tab: 11, title: "Cheat sheet"/);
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
    assert.match(lyrics, /backingWidth = retain \? Math\.max\(panelWidth, compactBackingWidth\) : compactWidth/);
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

test('compact and expanded lyrics dodge transient surfaces at every anchor', () => {
    const main = read('ui/qml/Main.qml');
    const lyrics = read('ui/qml/modules/TopLyricsWindow.qml');
    assert.match(main, /property var topLyrics: TopLyricsWindow \{[\s\S]*?avoidRects: root\.popupObstacles\.concat\(root\.notificationRect, root\.osdRect, leftBar\.tooltipRect\)/);
    const context = vm.createContext({});
    vm.runInContext(read('ui/qml/components/SurfaceLayout.js').replace(/^\.pragma library\s*/, ''), context);
    const bounds = { x: 60, y: 14, width: 1846, height: 1052 };
    const insets = { left: 52, top: 6, right: 6, bottom: 6 };
    for (const position of ['top_left', 'top_center', 'top_right', 'center_left',
        'center_right', 'bottom_left', 'bottom_center', 'bottom_right']) {
        for (const [width, height] of [[138, 32], [542, 48], [444, 478]]) {
            const origin = context.anchor(position, width, height, 1920, 1080, insets, 8);
            const notification = { ...origin, width: 356, height: 120 };
            const scene = vm.createContext({ SurfaceLayout: context, avoidDrawers: true,
                clampedRect: { ...origin, width, height }, avoidRects: [notification], layoutBounds: bounds });
            const expression = lyrics.match(/readonly property var avoidedPosition: ([\s\S]*?)\n    property real anchorX:/)[1];
            const actual = vm.runInContext(expression, scene);
            assert.ok(!actual.blocked);
            assert.ok(actual.x >= bounds.x && actual.y >= bounds.y);
            assert.ok(actual.x + width <= bounds.x + bounds.width);
            assert.ok(actual.y + height <= bounds.y + bounds.height);
            assert.ok(actual.x + width + 12 <= notification.x || actual.x >= notification.x + notification.width + 12 ||
                actual.y + height + 12 <= notification.y || actual.y >= notification.y + notification.height + 12);
            scene.avoidRects = [];
            const restored = vm.runInContext(expression, scene);
            assert.equal(restored.x, origin.x);
            assert.equal(restored.y, origin.y);
        }
    }
});

test('preview is an independent obstacle and popup avoidance cannot feed back through its own visibility', () => {
    const main = read('ui/qml/Main.qml');
    const preview = read('ui/qml/modules/TaskbarPeekWindow.qml');
    assert.match(main, /previewRect: taskbarPeek && taskbarPeek\.visible/);
    assert.match(main, /drawerRects\(false\)\.concat\(previewRect\)/);
    assert.match(main, /targetRects: root\.drawerRects\(true\).*\.concat\(root\.previewRect\)/);
    const obstacles = main.match(/readonly property var popupObstacles: ([\s\S]*?)\r?\n\r?\n/)[1];
    assert.match(obstacles, /topRightNotif\.wantsVisible \|\| topRightNotif\.revealProgress > 0/);
    assert.doesNotMatch(obstacles, /topRightNotif\.visible/);
    assert.match(preview, /color: Theme\.surface\s/);
});

test('drawer native closes only change their logical state and let the visibility binding finish the animation', () => {
    for (const file of ['TopDrawerWindow', 'LeftPopoutWindow', 'BottomLauncherWindow', 'LaunchpadWindow', 'TopRightNotifWindow']) {
        assert.match(read(`ui/qml/modules/${file}.qml`), /onClosing: event => \{\s+event\.accepted = false/);
    }
});

test('settings retains draft pages and unloads the Lyrics preview when hidden', () => {
    const settings = read('ui/qml/components/SettingsView.qml');
    for (let tab = 0; tab <= 8; tab++) {
        if (tab === 3) continue;
        assert.match(settings, new RegExp(`active: root\\.currentTab === ${tab} \\|\\| item !== null; (?:visible: root\\.currentTab === ${tab}; )?sourceComponent: tab${tab}Component`));
    }
    assert.match(settings, /visible: root.currentTab === 3; active: visible; sourceComponent: tab3Component/);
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

test('crypto chart includes a one-year range with year labels', () => {
    const view = read('ui/qml/components/CryptoView.qml');
    assert.match(view, /\{ days: 365, label: "1Y" \}/);
    assert.match(view, /days >= 365 \? " " \+ d\.getFullYear\(\)/);
    assert.match(view, /Core\.requestCryptoChart\(root\.activeCoin\.id, modelData\.days\)/);
});

test('popout titles and the active coin name align vertically with their icons', () => {
    const popout = read('ui/qml/modules/LeftPopoutWindow.qml');
    const crypto = read('ui/qml/components/CryptoView.qml');
    assert.match(popout, /Layout\.alignment: Qt\.AlignVCenter\s+text: popoutWin\.sectionTitle\(popoutWin\.section\)[\s\S]*?verticalAlignment: Text\.AlignVCenter/);
    assert.match(crypto, /text: root\.activeCoin \? root\.activeCoin\.name : "Loading\.\.\."[\s\S]*?verticalAlignment: Text\.AlignVCenter/);
});

test('rounded image layers are disabled while their image source is inactive', () => {
    const image = read('ui/qml/components/RoundedImage.qml');
    assert.match(image, /source: root\.visible && \(!root\.Window\.window \|\| root\.Window\.window\.visible\) \? root\.source : ""/);
    assert.match(image, /layer\.enabled: root\.visible && \(!root\.Window\.window \|\| root\.Window\.window\.visible\)/);
});

test('notification activation does not toggle foreground apps', () => {
    const notifications = read('crates/core/src/notifications.rs');
    const running = read('crates/core/src/running_apps.rs');
    assert.match(notifications, /running_apps::activate_window\(target/);
    assert.match(running, /if toggle && !root_minimized && !popup_minimized/);
});

test('keyboard helper waits for Core before hooking input and Core retires shortcuts before UI teardown', () => {
    const helper = read('crates/core/src/hotkey.rs').split('pub fn run_elevated_keyhook()')[1].split('/// Injects')[0];
    assert.match(helper, /connect_keyhook_pipes\(\) else.*?continue;.*?SetWindowsHookExW.*?Ok\(Some\(thread_id\)\).*?run_elevated_keyhook_session\(/s);
    assert.match(read('crates/core/src/lib.rs'), /drop\(hotkey_guard\);.*?ipc\.broadcast\(&CoreToUi::Shutdown\)/s);
});

test('Mode 2 delegates native taskbar state to its keeper and avoids parking on telemetry ticks', () => {
    const taskbar = read('crates/core/src/taskbar.rs');
    assert.equal(taskbar.includes('ABM_SETSTATE'), false);
    assert.doesNotMatch(taskbar, /HWND_BROADCAST/);
    const keeper = read('crates/core/src/watchdog_mode.rs');
    assert.match(keeper, /keep_taskbar_autohide\(/);
    assert.match(keeper, /original \| ABS_AUTOHIDE/);
    assert.match(keeper, /if set_state\(original\)/);
    assert.match(keeper, /let Ok\(release_handle\) = OpenEventW/);
    assert.ok(keeper.indexOf('let Ok(ready_handle)') < keeper.indexOf('let should_restore ='));
    const surface = read('ui/src/win_surface.cpp');
    const cache = surface.slice(surface.indexOf('const int physSize', surface.indexOf('void WinSurfaceHelper::registerAppBar')), surface.indexOf('if (m_registeredAppBarWidths.value'));
    assert.doesNotMatch(cache, /arg\(taskbarHidden\)/);
    assert.match(cache, /uEdge == ABE_BOTTOM && !taskbarHidden/);
    const core = read('crates/core/src/lib.rs');
    const tick = core.slice(core.indexOf('// 3. Adaptive system telemetry tick'), core.indexOf('let sys = sys_providers.sample_telemetry()', core.indexOf('// 3. Adaptive system telemetry tick')));
    assert.match(tick, /taskbar_guard.refresh_hidden/);
    assert.match(core, /UiToCore::PinShellWindows \{ hwnds \} => \{\s*awaiting_bar = None;/);
    assert.ok(tick.includes('taskbar_guard.refresh_hidden(bottom_reserved, awaiting_bar.is_none())'));
    assert.match(core, /taskbar_guard\.stop_winevent_guard\(\);.*?ipc\.broadcast\(&CoreToUi::Shutdown\).*?ui_supervisor\.finish_shutdown\(\);.*?let taskbar_restored = taskbar_guard\.disable_soft_replacement\(\);/s);
    assert.match(core, /let taskbar_restored =.*?finish_work_area_notifications\(\);.*?CloseHandle\(shutdown_event\);.*?ack.try_send\(\(\)\);.*?taskbar_restored\?;/s);
});

test('installed counters run on demand without logon trigger or their own elevation prompt', () => {
    const setup = read('crates/installer/src/main.rs');
    assert.equal(setup.includes('TASK_TRIGGER_LOGON'), false);
    assert.match(setup, /if !sandbox {[^}]*helper_registered = ensure_keyhook_task/);
    const hook = read('crates/core/src/hotkey.rs');
    const usage = hook.slice(hook.indexOf('fn request_usage_helper'), hook.indexOf('fn spawn_keyhook_helper'));
    assert.match(usage, /start_scheduled_keyhook/);
    assert.doesNotMatch(usage, /ShellExecuteExW/);
});

test('taskbar shutdown keeps its recovery keeper alive until Windows settings are restored', () => {
    const taskbar = read('crates/core/src/taskbar.rs');
    assert.match(taskbar, /deadline = std::time::Instant::now\(\) \+ std::time::Duration::from_secs\(2\)/);
    assert.match(taskbar, /match child\.try_wait\(\)/);
    assert.doesNotMatch(taskbar, /child\.kill\(\)/);
    assert.match(taskbar, /restored = child\.wait\(\)\.is_ok_and\(\|status\| status\.success\(\)\)/);
    assert.match(taskbar, /self\.watchdog_child = Some\(child\);.*?let armed =/s);
});

test('IPC writes cancel stalled pipe operations and shutdown still cleans up', () => {
    const main = read('ui/src/main.cpp');
    assert.match(main, /shutdownRequested[\s\S]*?QCoreApplication::exit\(0\)/);
    assert.match(main, /aboutToQuit[\s\S]*?unregisterAllAppBars[\s\S]*?ipcClient\.stop/);
    const core = read('crates/core/src/lib.rs');
    const flag = core.match(/ipc\.start_accept_loop\(Arc::clone\(&([a-z_]+)\)/)[1];
    const shutdown = core.indexOf('ipc.broadcast(&CoreToUi::Shutdown)');
    assert.ok(shutdown >= 0 && core.indexOf(flag + '.store(false') > shutdown,
        'IPC readers must stay connected until Core sends shutdown');
    const client = read('ui/src/ipc_client.cpp');
    assert.match(client, /constexpr DWORD kIpcWriteTimeoutMs = 250/);
    assert.match(client, /m_running\.store\(false\);/);
    assert.match(client, /WaitForMultipleObjects\(4, events, FALSE, timeout\)/);
    assert.match(client, /CancelIoEx\(hPipe, nullptr\)/);
    const enqueue = client.slice(client.indexOf('bool IpcClient::sendJsonLine'), client.indexOf('void IpcClient::reportSendError'));
    assert.match(enqueue, /m_outbound\.size\(\) < kMaxOutboundCommands/);
    assert.doesNotMatch(enqueue, /WriteFile|WaitFor|GetOverlappedResult/);
    assert.match(client, /m_workerThread->wait\(\);\s+delete m_workerThread/);
    assert.doesNotMatch(client, /if \(!m_running\.exchange\(false\)\) \{\s*return;/);
});

test('lyrics and vinyl avoid edge clipping', () => {
    const lyrics = read('ui/qml/modules/TopLyricsWindow.qml');
    const widget = read('ui/qml/modules/DesktopWidgetWindow.qml');
    assert.match(lyrics, /property int compactHoldWidth: compactWidth/);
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

test('notification popup keeps the newest four items in Core order', () => {
    const source = read('ui/qml/modules/TopRightNotifWindow.qml');
    const updateQueue = source.match(/pendingQueue = newOnes\.concat\(pendingQueue\)\.slice\(0, 4\)/)?.[0];
    assert.ok(updateQueue);
    assert.doesNotMatch(source, /for (let j = newOnes.length - 1; j >= 0; --j)/);
    const state = vm.createContext({ pendingQueue: [], newOnes: [] });
    vm.runInContext(updateQueue, state);
    state.pendingQueue = [3, 4];
    state.newOnes = [6, 5, 1, 2];
    vm.runInContext(updateQueue, state);
    assert.deepEqual(Array.from(state.pendingQueue), [6, 5, 1, 2]);
    state.pendingQueue = [];
    state.newOnes = [6, 5, 4, 3, 2, 1];
    vm.runInContext(updateQueue, state);
    assert.deepEqual(Array.from(state.pendingQueue), [6, 5, 4, 3]);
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

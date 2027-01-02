const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const vm = require('node:vm');
const { test } = require('node:test');

const source = fs.readFileSync(path.join(__dirname, '../ui/qml/modules/TopDrawerWindow.qml'), 'utf8');
const frameSource = fs.readFileSync(path.join(__dirname, '../ui/qml/modules/ScreenFrameWindow.qml'), 'utf8');
const pill = frameSource.slice(frameSource.indexOf('objectName: "drawerHandle"'));
const clip = source.slice(source.indexOf('id: contentClip'), source.indexOf('id: contentArea'));
const expression = (text, name, indent) => text.match(new RegExp(
    `^ {${indent}}${name}: ([\\s\\S]*?)(?=\\n {${indent}}\\S)`, 'm'))[1].trim();
const property = name => source.match(new RegExp(
    `^ {4}(?:readonly )?property \\w+ ${name}: ([\\s\\S]*?)(?=\\n {4}\\S)`, 'm'))[1].trim();

function drawer(edge, width, height) {
    const metrics = { x: -1281, y: -721, width, height };
    const state = vm.createContext({
        drawerEdge: edge, isBarOnly: false, edgeInset: 6, expanded: false,
        expandedWidth: 500, expandedHeight: 396, visualWidth: 0, visualHeight: 0,
        surfaceCenter: 48, screenName: '', Core: { taskbarHidden: true },
        WinSurface: { monitorMetrics: () => metrics, placeFlushOnScreen() {} },
    });
    state.drawerWin = state;
    for (const name of ['isSideDrawer', 'collapsedWidth', 'collapsedHeight', 'surfaceOpen',
        'mediaControlsHeight', 'largeMediaCardHeight', 'whitelistHeight', 'audioPickerHeight', 'backingHeight']) {
        Object.defineProperty(state, name, { get: () => vm.runInContext(property(name), state) });
    }
    vm.runInContext(source.match(/function syncPosition\(\) {[\s\S]*?\n {4}}/)[0], state);
    for (const fn of source.match(/function panel[XY]\([wh]\) {[\s\S]*?\n {4}}/g)) vm.runInContext(fn, state);
    state.Qt = { callLater() {} };
    state.updateInputMask = () => {};
    return { state, metrics };
}

test('drawer content and fixed frame handle share the shader center throughout opening and closing', () => {
    for (const edge of ['left', 'right', 'top', 'bottom']) {
        for (const [width, height] of [[1280, 720], [1281, 721]]) {
            const { state, metrics } = drawer(edge, width, height);
            for (const [expanded, w, h, targetHeight] of [
                [false, state.collapsedWidth, state.collapsedHeight, 396],
                [true, 200.3, 150.7, 396],
                [true, 500, 396, 396],
                [true, 500, 330.5, 268],
                [true, 500, 268, 268],
                [false, 150.9, 120.3, 268],
                [false, state.collapsedWidth, state.collapsedHeight, 268],
            ]) {
                Object.assign(state, { expanded, visualWidth: w, visualHeight: h, expandedHeight: targetHeight });
                state.syncPosition();
                const axis = state.isSideDrawer ? 'y' : 'x';
                const size = state.isSideDrawer ? h : w;
                const clipStart = vm.runInNewContext(expression(clip, axis, 8), { drawerWin: state });
                assert.equal(state[axis] - metrics[axis] + clipStart + size / 2, state.shaderCenter,
                    `${edge}: content center at ${w}x${h}, window ${state.width}x${state.height}, start ${clipStart}`);
                const scope = { frameWin: { resolvedDrawerEdge: edge, drawerHandleInset: state.edgeInset,
                    width, height, drawerCenter: state.shaderCenter },
                    width: state.isSideDrawer ? 3 : 40, height: state.isSideDrawer ? 40 : 3 };
                const pillStart = vm.runInNewContext(expression(pill, axis, 8), scope);
                const pillSize = state.isSideDrawer ? scope.height : scope.width;
                assert.equal(pillStart + pillSize / 2, state.shaderCenter, `${edge}: fixed handle center`);
                const crossAxis = state.isSideDrawer ? 'x' : 'y';
                const crossStart = vm.runInNewContext(expression(pill, crossAxis, 8), scope);
                const limit = state.isSideDrawer ? width : height;
                assert.equal(crossStart, edge === 'left' || edge === 'top' ? state.edgeInset : limit - state.edgeInset - 3);
            }
        }
    }
});

test('handle belongs to the fixed click-through frame and has no opening animation or visibility toggle', () => {
    assert.match(pill, /visible: frameWin\.drawerHandleVisible/);
    assert.match(pill, /z: frameWin\.drawerHandleCovered \? -1 : 1/);
    assert.doesNotMatch(pill, /expanded|surfaceOpen|visualWidth|visualHeight|Behavior/);
    assert.doesNotMatch(source, /objectName: "drawerHandle"/);
    const main = fs.readFileSync(path.join(__dirname, '../ui/qml/Main.qml'), 'utf8');
    assert.match(main, /drawerHandleVisible: topDrawer\.hoverAllowed/);
    assert.match(main, /drawerHandleCovered: topDrawer\.surfaceOpen/);
});

test('pill waits for exact collapse and collapsed frame-style transitions in either direction', () => {
    for (const edge of ['left', 'right', 'top', 'bottom']) {
        const { state } = drawer(edge, 1280, 720);
        state.visualWidth = state.collapsedWidth;
        state.visualHeight = state.collapsedHeight;
        assert.equal(state.surfaceOpen, false);
        const depth = state.isSideDrawer ? 'visualWidth' : 'visualHeight';
        state[depth] += 0.1;
        assert.equal(state.surfaceOpen, true, `${edge}: still collapsing`);
        state[depth] -= 0.2;
        assert.equal(state.surfaceOpen, true, `${edge}: collapsed depth still growing after style change`);
        state.isBarOnly = true;
        for (const size of [6, 3, 0]) {
            state[depth] = size;
            assert.equal(state.surfaceOpen, size !== 0, `${edge}: switching to bar-only`);
        }
        state.isBarOnly = false;
        for (const size of [0, 3, 6]) {
            state[depth] = size;
            assert.equal(state.surfaceOpen, size !== 6, `${edge}: restoring the collapsed drawer`);
        }
    }
});

test('collapse timer protects both whitelist editors and the style switch guard', () => {
    const timer = source.slice(source.indexOf('id: collapseTimer'), source.indexOf('Component.onCompleted'));
    const handler = timer.match(/onTriggered: ({[\s\S]*\n {8}})/)[1];
    for (const focused of ['wlInput', 'lyricWlInput', 'styleSwitchGuard', 'drawerHover', 'none']) {
        const state = { drawerWin: { expanded: true }, drawerHover: { hovered: focused === 'drawerHover' },
            wlInput: { activeFocus: focused === 'wlInput' }, lyricWlInput: { activeFocus: focused === 'lyricWlInput' },
            styleSwitchGuard: { running: focused === 'styleSwitchGuard' } };
        vm.runInNewContext(handler, state);
        assert.equal(state.drawerWin.expanded, focused !== 'none', focused);
    }
});

test('tray waits for native menu completion before checking the cursor, but explicit close cancels', () => {
    const qml = fs.readFileSync(path.join(__dirname, '../ui/qml/modules/LeftPopoutWindow.qml'), 'utf8');
    const handler = qml.match(/id: trayMenuWatchTimer[\s\S]*?onTriggered: ({[\s\S]*?\n {8}})/)[1];
    for (const action of ['inside', 'outside', 'close']) {
        let open = true, inside = false, cancels = 0;
        const state = vm.createContext({
            expanded: true, section: 'tray', Core: { setPopoutState() {} },
            focusGuardTimer: { stop() {} }, hoverAutoCloseTimer: { stop() {} },
            trayMenuWatchTimer: { start() {}, stop() {} }, trayMenuGraceTimer: { restart() {}, stop() {} },
            WinSurface: { isNativeMenuOrPopupOpen: pid => pid === 42 && open, cursorInWindow: () => inside,
                cancelNativeMenu() { cancels++; } },
        });
        state.popoutWin = state;
        for (const name of ['close', 'beginTrayContextMenuHold', 'finishTrayContextMenuHold']) {
            vm.runInContext(qml.match(new RegExp(`function ${name}\\([^)]*\\) {[\\s\\S]*?\\n {4}}`))[0], state);
        }
        const tick = vm.runInContext(`() => ${handler}`, state);
        state.beginTrayContextMenuHold(42);
        tick();
        tick();
        assert.equal(cancels, 0, 'hover outside must not cancel an open menu');
        assert.equal(state.expanded, true);
        assert.equal(state.trayMenuHold, true);
        if (action === 'close') {
            state.close();
        } else {
            inside = action === 'inside';
            open = false;
            tick();
        }
        assert.equal(state.trayMenuHold, false, action);
        assert.equal(state.expanded, action === 'inside', action);
        assert.equal(cancels, action === 'close' ? 1 : 0, action);
    }
});

test('bar hover cannot close or replace the tray while its menu is held', () => {
    const main = fs.readFileSync(path.join(__dirname, '../ui/qml/Main.qml'), 'utf8');
    const handler = main.match(/onHoverOpenPopoutRequested: (function[\s\S]*?\n {8}})/)[1];
    const changes = [];
    const leftPopout = { trayMenuHold: true, close: () => changes.push('close'),
        openSectionFromHover: section => changes.push(section) };
    const hover = vm.runInNewContext(`(${handler})`, { leftPopout, topDrawer: {},
        launchpadWin: { closePad() {}, openFromHover() {} }, bottomLauncher: { closeLauncher() {}, openFromHover() {} } });
    for (const section of ['search', 'launchpad', 'controls']) hover(section, 270);
    assert.deepEqual(changes, []);
    leftPopout.trayMenuHold = false;
    hover('controls', 270);
    assert.deepEqual(changes, ['controls']);
});

test('notification owns its fill and shares only liquid geometry with the frame', () => {
    const popup = fs.readFileSync(path.join(__dirname, '../ui/qml/modules/TopRightNotifWindow.qml'), 'utf8');
    const main = fs.readFileSync(path.join(__dirname, '../ui/qml/Main.qml'), 'utf8');
    const bindings = main.slice(main.indexOf('property var screenFrame:'), main.indexOf('property var leftBar:'));
    const mask = popup.slice(popup.indexOf('id: clipBox'), popup.indexOf('id: hoverArea'));
    const surface = { r: 0.1, g: 0.2, b: 0.3 };
    assert.match(mask, /color: "transparent"/);
    assert.deepEqual(vm.runInNewContext(expression(mask, 'fillColor', 8), {
        Theme: { surface, surfaceOpacity: 0.94 }, Qt: { rgba: (...values) => values },
    }), [0.1, 0.2, 0.3, 0.94]);
    assert.match(frameSource, /property real notifOpacity: frameWin\.notifOpacity/);
    assert.match(frameSource, /property vector4d notifRadii: frameWin\.notificationRadii/);
    for (const animationStyle of ['morph', 'slide', 'fade', 'scale', 'bounce']) {
        for (const reveal of [0, 0.01, 0.5, 1]) {
            for (const [fullscreenActive, obstructed] of [[false, false], [true, false], [false, true]]) {
                const state = vm.createContext({ animationStyle, reveal, obstructed,
                    Core: { fullscreenActive }, wantsVisible: !fullscreenActive,
                    cardWidth: 356, cardHeight: 150, visualX: 919, visualY: 52,
                    layoutBounds: { x: 52, y: 6, width: 1223, height: 708 } });
                state.notifWin = state;
                for (const name of ['revealProgress', 'shapeScale', 'visualWidth', 'visualHeight',
                    'surfaceOpacity', 'windowLocalX', 'windowLocalY']) {
                    const value = expression(popup, `readonly property \\w+ ${name}`, 4);
                    Object.defineProperty(state, name, { get: () => vm.runInContext(value, state) });
                }
                state.visible = vm.runInContext(expression(popup, 'visible', 4), state);
                for (const [binding, prop] of [['notifWidth', 'width'], ['notifHeight', 'height'],
                    ['notifOpacity', 'opacity']]) {
                    for (const floating of [false, true]) {
                        state.floating = floating;
                        const scope = { topRightNotif: state };
                        scope.mergePopup = vm.runInNewContext(expression(bindings, 'readonly property bool mergePopup', 8), scope);
                        assert.equal(vm.runInNewContext(expression(bindings, binding, 8), scope),
                            state.visible && !floating ? vm.runInContext(expression(mask, prop, 8), state) : 0);
                    }
                }
                for (const axis of ['X', 'Y']) {
                    assert.equal(vm.runInNewContext(expression(bindings, 'notif' + axis, 8), { topRightNotif: state }),
                        state['windowLocal' + axis] + vm.runInContext(expression(mask, axis.toLowerCase(), 8), state));
                }
            }
        }
    }
});

test('surface shaders preserve unassociated RGB when changing premultiplied color alpha', () => {
    const fillShader = fs.readFileSync(path.join(__dirname, '../ui/shaders/surface_fill.frag'), 'utf8');
    const frameShader = fs.readFileSync(path.join(__dirname, '../ui/shaders/caelestia_frame.frag'), 'utf8');
    const fill = fillShader.match(/fragColor = vec4\((fillColor\.rgb[\s\S]+), alpha\);/)[1];
    const frame = frameShader.match(/vec3 rgb = ([\s\S]*?);/)[1];
    for (const opacity of [0, 0.25, 0.52, 0.75, 1]) {
        for (const channel of [0.08, 0.4, 0.91]) {
            for (const coverage of [0, 0.3, 1]) {
                const color = { rgb: channel * opacity, a: opacity };
                const alpha = opacity * coverage;
                const pixel = vm.runInNewContext(fill, { fillColor: color, alpha, max: Math.max });
                assert.ok(Math.abs(pixel - channel * alpha) < 1e-8);
                for (const rim of [0, 0.5, 1]) {
                    const rimAlpha = 0.28, rimChannel = 0.6;
                    const rgb = vm.runInNewContext(frame, { fillColor: color,
                        rimColor: { rgb: rimChannel * rimAlpha, a: rimAlpha }, rim,
                        max: Math.max, mix: (a, b, t) => a + (b - a) * t });
                    const expected = (channel + (rimChannel - channel) * rim * rimAlpha) * alpha;
                    assert.ok(Math.abs(rgb * alpha - expected) < 1e-8);
                }
            }
        }
    }
});

test('local card residual alpha preserves transparency over both desktop and drawers', () => {
    const shader = fs.readFileSync(path.join(__dirname, '../ui/shaders/caelestia_frame.frag'), 'utf8');
    const alpha = shader.match(/alpha = (max\(0\.0, \(alpha - cardAlpha\)[^;]+);/)[1];
    for (const fill of [0.25, 0.5, 0.94, 1]) {
        for (const reveal of [0, 0.01, 0.5, 1]) {
            for (const base of [0, 0.3, 1]) {
                for (const card of [0, 0.4, 1]) {
                    const mask = base + (Math.max(base, card) - base) * reveal;
                    const cardAlpha = fill * card * reveal;
                    const residual = vm.runInNewContext(alpha, { alpha: fill * mask, cardAlpha, max: Math.max });
                    assert.ok(Math.abs(cardAlpha + residual * (1 - cardAlpha) - fill * mask) < 1e-8);
                    if (card === 1 && reveal === 1) assert.equal(residual, 0);
                }
            }
        }
    }
});

test('every frame-backed drawer owns a masked fill independently of content fades', () => {
    for (const file of ['TopDrawerWindow', 'LeftPopoutWindow', 'BottomLauncherWindow', 'LaunchpadWindow', 'OsdWindow']) {
        const qml = fs.readFileSync(path.join(__dirname, `../ui/qml/modules/${file}.qml`), 'utf8');
        const body = qml.slice(qml.indexOf('objectName: "surfaceBackground"'));
        assert.match(body, /fillColor: Qt\.rgba\(Theme\.surface\.r, Theme\.surface\.g, Theme\.surface\.b,/);
        assert.match(body, /cornerRadii: /);
        assert.match(body, /textureBounds: /);
        if (file === 'LaunchpadWindow') {
            assert.match(body, /radius: lpWin\.drawerMode \? 0 : 22/);
            assert.match(body, /ColumnLayout \{\s*opacity: lpWin\.drawerMode \? lpWin\.reveal : 1/);
        }
    }
    const shader = fs.readFileSync(path.join(__dirname, '../ui/shaders/caelestia_frame.frag'), 'utf8');
    for (const rect of ['drawerCardRect', 'popoutCardRect', 'launcherRect', 'launchpadRect', 'osdRect', 'notifRect'])
        assert.match(shader, new RegExp(`localAlpha \\*= 1\\.0 - surfaceCoverage\\(cardDistance\\(p, ${rect},`));
    const alpha = shader.match(/alpha = (max\(0\.0, \(alpha - cardAlpha\)[^;]+);/)[1];
    for (const fill of [0.35, 0.5, 0.94, 1]) {
        for (const coverages of [[1, 0], [0.3, 0], [0.4, 0.6], [1, 1]]) {
            const cardAlpha = fill * (1 - coverages.reduce((left, coverage) => left * (1 - coverage), 1));
            const target = Math.max(fill, cardAlpha);
            const residual = vm.runInNewContext(alpha, { alpha: target, cardAlpha, max: Math.max });
            assert.ok(Math.abs(cardAlpha + residual * (1 - cardAlpha) - target) < 1e-8);
        }
    }
});

test('backgrounds only read and mask visible surfaces above their native layer', () => {
    const main = fs.readFileSync(path.join(__dirname, '../ui/qml/Main.qml'), 'utf8');
    const win = x => ({ visible: true, visualX: x, visualY: 0, visualWidth: 60, visualHeight: 80, surfaceRadii: x });
    const scope = vm.createContext({
        topRightNotif: { ...win(1), surfaceOpacity: 0.4 }, launchpadWin: { ...win(2), drawerMode: true },
        bottomLauncher: win(3), topDrawer: { visible: true, surfaceOpen: true }, leftPopout: { visible: true },
        screenFrame: { drawerBodyRect: { x: 4, y: 0, width: 60, height: 80 }, drawerBodyRadii: 4,
            popoutBodyRect: { x: 5, y: 0, width: 60, height: 80 }, popoutBodyRadii: 5 },
        get rightOsd() { throw Error('OSD has no surface beneath it'); },
    });
    vm.runInContext(main.match(/function backgroundOccluders\(role\) {[\s\S]*?\n {4}}/)[0], scope);
    const roles = ['notif', 'launchpad', 'launcher', 'drawer', 'popout', 'osd'];
    for (const [i, role] of roles.entries()) {
        assert.deepEqual(Array.from(scope.backgroundOccluders(role), c => [c.x, c.radii, c.opacity]),
            [[1, 1, 0.4], [2, 2, 1], [3, 3, 1], [4, 4, 1], [5, 5, 1]].slice(0, i));
    }
    scope.topRightNotif.surfaceOpacity = 0;
    scope.launchpadWin.drawerMode = false;
    scope.bottomLauncher.visualWidth = 0.5;
    scope.topDrawer.surfaceOpen = false;
    scope.leftPopout.visible = false;
    assert.equal(scope.backgroundOccluders('osd').length, 0);
    Object.defineProperty(scope.bottomLauncher, 'visualX', { get() { throw Error('read own geometry'); } });
    scope.bottomLauncher.visualWidth = 100;
    assert.equal(scope.backgroundOccluders('launcher').length, 0);
});

test('higher local cards replace rather than stack background opacity during transitions', () => {
    const shader = fs.readFileSync(path.join(__dirname, '../ui/shaders/surface_fill.frag'), 'utf8');
    assert.match(shader, /\(fillColor\.a - aboveAlpha\) \/ max\(1\.0 - aboveAlpha, 0\.0001\)/);
    for (const fill of [0.35, 0.5, 0.94, 1]) {
        for (const coverage of [[1, 1], [0.3, 0.8], [1, 0.5, 0.4], [0, 0.5, 1, 0.5, 0.2, 0.1]]) {
            let above = 0, union = 0;
            for (const mask of coverage) {
                const local = Math.max(0, (fill - above) / Math.max(1 - above, 0.0001)) * mask;
                above += local * (1 - above);
                union += mask * (1 - union);
                assert.ok(Math.abs(above - fill * union) < 1e-8);
            }
        }
    }
});

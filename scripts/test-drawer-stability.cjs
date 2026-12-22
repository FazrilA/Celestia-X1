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
    for (const name of ['isSideDrawer', 'collapsedWidth', 'collapsedHeight', 'surfaceOpen']) {
        Object.defineProperty(state, name, { get: () => vm.runInContext(property(name), state) });
    }
    vm.runInContext(source.match(/function syncPosition\(\) {[\s\S]*?\n {4}}/)[0], state);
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

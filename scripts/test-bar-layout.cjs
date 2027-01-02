const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const vm = require('node:vm');
const { test } = require('node:test');

const qml = fs.readFileSync(path.join(__dirname, '../ui/qml/components/SettingsView.qml'), 'utf8');
const reorder = vm.runInNewContext(`(root, Core) => (${qml.match(/function reorderBarWidget\(from, to\) \{[\s\S]*?\n                \}/)[0]})`);

test('bar drops preserve intervening order and visibility across sections', () => {
    const orderedBarLayout = ['top', 'center', 'bottom'].flatMap(section =>
        [0, 1, 2].map(i => ({ id: section + i, section, visible: i !== 1 })));
    for (const from of orderedBarLayout.keys()) {
        for (const to of orderedBarLayout.keys()) {
            const calls = [];
            reorder({ orderedBarLayout }, {
                reorderBarWidget(id, target) { calls.push([id, target]); }
            })(from, to);
            assert.deepEqual(calls, from === to ? [] : [[orderedBarLayout[from].id, orderedBarLayout[to].id]]);
        }
    }
});

test('same-row and invalid drops send no commands', () => {
    const drop = reorder({ orderedBarLayout: [{ id: 'a', section: 'top' }] }, {});
    drop(0, 0);
    drop(0, -1);
    drop(-1, 0);
    drop(0, 1);
});

test('running-app wheel scrolling follows the ListView origin after model changes', () => {
    const source = fs.readFileSync(path.join(__dirname, '../ui/qml/modules/LeftBarWindow.qml'), 'utf8');
    const taskbar = source.slice(source.indexOf('id: compTaskbar'));
    const handler = taskbar.match(/onWheel: (function\(wheel\) \{[\s\S]*?\n {24}\})/)[1];
    const makeWheel = vm.runInNewContext(`(barWin, taskbarList) => (${handler})`);
    for (const horizontal of [false, true]) {
        for (const origin of [-90, 0, 102]) {
            const axis = horizontal ? 'X' : 'Y';
            const list = { width: 70, height: 70, contentWidth: 358, contentHeight: 358,
                originX: origin, originY: origin, contentX: origin, contentY: origin };
            const wheel = makeWheel({ isHorizontal: horizontal, cancelPendingPeek() {} }, list);
            for (let i = 0; i < 20; ++i) wheel({ angleDelta: { y: 120 } });
            assert.equal(list['content' + axis], origin);
            for (let i = 0; i < 20; ++i) wheel({ angleDelta: { y: -120 } });
            assert.equal(list['content' + axis], origin + 288);
        }
    }
});

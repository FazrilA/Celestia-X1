const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const vm = require('node:vm');
const { test } = require('node:test');

const layout = vm.createContext({});
vm.runInContext(fs.readFileSync(path.join(__dirname, '../ui/qml/components/SurfaceLayout.js'), 'utf8')
    .replace(/^\.pragma library\s*/, ''), layout);

const edges = ['left', 'right', 'top', 'bottom'];
const positions = ['top_left', 'top_center', 'top_right', 'center_left', 'center_right',
    'bottom_left', 'bottom_center', 'bottom_right'];

test('tray refresh keeps space beside long text and Clear matches DND', () => {
    const component = name => fs.readFileSync(path.join(__dirname, `../ui/qml/components/${name}.qml`), 'utf8');
    assert.match(component('TrayMenuView'), /Layout.minimumWidth: 0[\s\S]*wrapMode: Text.Wrap\s*maximumLineCount: 4[\s\S]*elide: Text.ElideRight\s*}\s*StyledRect {\s*Layout.minimumWidth: 26/);
    assert.match(component('NotificationsView'), /text: "Clear"; font.pixelSize: 10; font.bold: true/);
});

test('notification dismissal preserves the visible offset or follows the bottom', () => {
    const source = fs.readFileSync(path.join(__dirname, '../ui/qml/components/NotificationsView.qml'), 'utf8');
    const rows = [1, 2, 3, 4, 5].map(id => ({ id }));
    const feed = vm.createContext({
        Core: { notifications: rows.slice(0, -1) }, model: rows, ListView: { Beginning: 0 },
        finishMotion: { running: false }, removing: [], recovery: { stop() {} },
        atYBeginning: false, atYEnd: false, originY: 0, contentY: 115, height: 200,
        indexAt: () => 1, itemAtIndex: i => ({ y: i * 100, modelData: feed.model[i] }),
        forceLayout() { feed.contentY = 0; feed.count = feed.model.length; feed.contentHeight = feed.count * 100; },
        positionViewAtIndex(i) { feed.contentY = i * 100; },
        positionViewAtEnd() { feed.contentY = feed.contentHeight - feed.height; },
    });
    vm.runInContext(source.match(/function syncFeed\(\) {[\s\S]*?\n {12}}/)[0], feed);
    feed.syncFeed();
    assert.equal(feed.contentY, 115);
    feed.atYEnd = true;
    feed.contentY = 200;
    feed.Core.notifications = rows.slice(0, -2);
    feed.syncFeed();
    assert.equal(feed.contentY, 100);
    feed.removing = [2];
    feed.Core.notifications = [{id: 6}, ...rows];
    feed.syncFeed();
    assert.equal(feed.model.some(row => row.id === 2), false);
    assert.equal(feed.model[0].id, 6);
    feed.Core.notifications = feed.model;
    feed.syncFeed();
    assert.equal(feed.removing.length, 0);
});

test('notification dodges flush along the nearest available axis', () => {
    const bounds = { x: 0, y: 52, width: 1280, height: 668 };
    const card = { x: 924, y: 52, width: 356, height: 120 };
    for (const [width, height, x, y] of [[382, 514, 542, 52], [368, 180, 924, 232], [280, 294, 644, 52], [280, 120, 924, 172]]) {
        const panel = { x: 1280 - width, y: 52, width, height };
        const pos = layout.avoid(card, [panel], bounds, 0);
        assert.deepEqual({ ...pos }, { x, y });
        inside({ ...card, ...pos }, bounds);
    }
});

test('a fully obstructed work area defers the popup until free space returns', () => {
    const bounds = { x: 52, y: 0, width: 440, height: 360 };
    const card = { x: 136, y: 0, width: 356, height: 120 };
    assert.equal(layout.avoid(card, [bounds], bounds, 0).blocked, true);
    const clear = layout.avoid(card, [{ ...bounds, height: 240 }], bounds, 0);
    assert.deepEqual({ ...clear }, { x: 136, y: 240 });
});

test('contact corners follow the shared segment on both surfaces', () => {
    const bounds = { left: 0, top: 0, right: 1280, bottom: 720 };
    const panel = { x: 400, y: 80, width: 280, height: 294 };
    const below = { x: 324, y: 374, width: 356, height: 120 };
    const beside = { x: 680, y: 80, width: 356, height: 120 };
    const radii = (r, other) => Object.values(layout.cornerRadii(r, bounds, 20, [other]));
    assert.deepEqual(radii(panel, below), [20, 20, 0, 0]);
    assert.deepEqual(radii(below, panel), [20, 0, 20, 20]);
    assert.deepEqual(radii(beside, panel), [0, 20, 20, 0]);
    assert.deepEqual(radii(panel, beside), [20, 0, 20, 20]);
    assert.deepEqual(radii(panel, { ...beside, y: 86, height: 280 }), [20, 6, 8, 20]);
    assert.deepEqual(radii(panel, { ...beside, x: 683 }), [20, 20, 20, 20]);
    assert.deepEqual(radii(panel, { ...beside, y: 374 }), [20, 20, 20, 20]);
    assert.deepEqual(radii(panel, { ...beside, width: 0 }), [20, 20, 20, 20]);
});

test('intermediate positions clear fractional drawer bounds and a second obstacle', () => {
    const bounds = { x: 5, y: 52, width: 1270, height: 668 };
    const card = { x: 919, y: 52, width: 356, height: 124 };
    for (let i = 0; i <= 100; ++i) {
        const obstacles = layout.pixelObstacles([
            {x: 907, y: 52, width: 368, height: 4.68 * i},
            {x: 550, y: 52, width: 300.5, height: 200}
        ]);
        const placed = { ...card, ...layout.avoid(card, obstacles, bounds, 0) };
        inside(placed, bounds);
        for (const o of obstacles) {
            assert.ok(placed.x + placed.width <= o.x || placed.x >= o.x + o.width ||
                placed.y + placed.height <= o.y || placed.y >= o.y + o.height);
        }
    }
});

function inside(rect, bounds) {
    assert.ok(rect.x >= bounds.x && rect.y >= bounds.y, JSON.stringify(rect));
    assert.ok(rect.x + rect.width <= bounds.x + bounds.width, JSON.stringify(rect));
    assert.ok(rect.y + rect.height <= bounds.y + bounds.height, JSON.stringify(rect));
}

test('all bar edges and popup positions stay inside the usable screen', () => {
    for (const edge of edges) {
        for (const style of ['full', 'top_left', 'left_only']) {
            const ins = layout.insets(edge, 52, style, true, 6, 'auto');
            const bounds = { x: ins.left, y: ins.top,
                width: 1280 - ins.left - ins.right, height: 720 - ins.top - ins.bottom };
            for (const position of positions) {
                const point = layout.anchor(position, 356, 160, 1280, 720, ins, 0);
                inside({ ...point, width: 356, height: 160 }, bounds);
            }
            for (const drawer of edges) {
                inside(layout.edgeRect(drawer, -1, 520, 376, 1280, 720, ins), bounds);
                inside(layout.edgeRect(drawer, 0, 520, 376, 1280, 720, ins), bounds);
                inside(layout.edgeRect(drawer, 2000, 520, 376, 1280, 720, ins), bounds);
            }
        }
    }
});

test('popup avoidance clears drawers on all four sides without leaving bounds', () => {
    const bounds = { x: 52, y: 6, width: 1222, height: 708 };
    for (const position of positions) {
        const ins = { left: 52, top: 6, right: 6, bottom: 6 };
        const point = layout.anchor(position, 356, 160, 1280, 720, ins, 0);
        const original = { ...point, width: 356, height: 160 };
        const drawer = { x: point.x, y: point.y, width: 400, height: 220 };
        const moved = { ...layout.avoid(original, [drawer], bounds, 12), width: 356, height: 160 };
        inside(moved, bounds);
        assert.ok(moved.x + moved.width + 12 <= drawer.x || moved.x >= drawer.x + drawer.width + 12
            || moved.y + moved.height + 12 <= drawer.y || moved.y >= drawer.y + drawer.height + 12,
        JSON.stringify({ position, moved, drawer }));
    }
});

test('avoidance preserves an unobstructed anchor and clamps oversized drawers', () => {
    const bounds = { x: 0, y: 0, width: 640, height: 480 };
    const rect = { x: 10, y: 20, width: 150, height: 80 };
    const point = layout.avoid(rect, [], bounds, 12);
    assert.equal(point.x, rect.x);
    assert.equal(point.y, rect.y);
    for (const edge of edges) {
        inside(layout.edgeRect(edge, -1, 1200, 900, 640, 480,
            { left: 0, top: 0, right: 0, bottom: 0 }), bounds);
    }
});

test('Bar + Drawer only reserves a perpendicular connecting edge', () => {
    const ins = layout.insets('left', 52, 'top_left', true, 6, 'right');
    assert.equal(ins.left, 52);
    assert.equal(ins.right, 0);
    assert.equal(ins.top, 0);
    const perpendicular = layout.insets('bottom', 52, 'top_left', true, 6, 'right');
    assert.equal(perpendicular.bottom, 52);
    assert.equal(perpendicular.right, 6);
    assert.equal(perpendicular.left, 0);
});

test('attached surfaces square only the corners touching an edge', () => {
    const bounds = { left: 52, top: 8, right: 1272, bottom: 712 };
    const cases = [
        [{ x: 52, y: 180, width: 340, height: 180 }, [0, 20, 20, 0]],
        [{ x: 880, y: 180, width: 392, height: 180 }, [20, 0, 0, 20]],
        [{ x: 500, y: 8, width: 320, height: 180 }, [0, 0, 20, 20]],
        [{ x: 500, y: 520, width: 320, height: 192 }, [20, 20, 0, 0]],
        [{ x: 52, y: 8, width: 320, height: 180 }, [0, 0, 20, 0]],
        [{ x: 880, y: 520, width: 392, height: 192 }, [20, 0, 0, 0]],
    ];

    for (const [rect, expected] of cases) {
        const radii = layout.cornerRadii(rect, bounds, 20);
        assert.deepEqual([radii.topLeft, radii.topRight, radii.bottomRight, radii.bottomLeft], expected);
    }
});

test('animated surface radii remain valid for tiny and non-square rectangles', () => {
    const bounds = { left: 0, top: 0, right: 2000, bottom: 1200 };
    for (const [w, h] of [[0, 0], [1, 4], [4, 1], [12, 160], [356, 8], [780, 540]]) {
        const radii = layout.cornerRadii({ x: 100, y: 100, width: w, height: h }, bounds, 22);
        for (const r of Object.values(radii)) {
            assert.ok(Number.isFinite(r) && r >= 0 && r <= Math.min(w, h) / 2,
                JSON.stringify({ w, h, r }));
        }
    }
});

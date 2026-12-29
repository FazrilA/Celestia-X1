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

test('avoidance clamps before testing clearance and preserves tie order on a rail', () => {
    const bounds = { x: 10, y: 20, width: 100, height: 100 };
    const card = { x: -8, y: 60, width: 20, height: 20 };
    const panel = { x: 35, y: 60, width: 20, height: 20 };
    assert.deepEqual({ ...layout.avoid(card, [null, panel], bounds, 5) }, { x: 10, y: 60 });
    assert.deepEqual({ ...layout.avoid(card, [panel], bounds, 6) }, { x: 10, y: 34 });
    const rail = { ...bounds, width: card.width };
    assert.deepEqual({ ...layout.avoid(card, [{ ...card, x: 10 }], rail, 4) }, { x: 10, y: 36 });
    assert.deepEqual({ ...layout.avoid(card, [rail], rail, 0) }, { x: 10, y: 60, blocked: true });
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

function clears(rect, obstacles, gap = 24) {
    for (const o of obstacles) {
        assert.ok(rect.x + rect.width + gap <= o.x || rect.x >= o.x + o.width + gap ||
            rect.y + rect.height + gap <= o.y || rect.y >= o.y + o.height + gap,
        JSON.stringify({ rect, o, gap }));
    }
}

test('OSD stays attached at the nearest free gap for every bar edge and frame style', () => {
    for (const edge of edges) {
        for (const style of ['full', 'top_left', 'bar_drawer_no_frame', 'left_only']) {
            const inset = layout.insets(edge, 52, style, true, 6, 'auto');
            const bounds = { x: inset.left, y: inset.top,
                width: 1280 - inset.left - inset.right, height: 720 - inset.top - inset.bottom };
            const vertical = edge === 'left' || edge === 'right';
            const coord = vertical ? 360 : 640;
            const drawer = layout.edgeRect(edge, coord, vertical ? 320 : 280,
                vertical ? 280 : 320, 1280, 720, inset);
            const rect = layout.avoidEdge(edge, coord, 186, 52, 1280, 720, inset, [drawer], 24);
            assert.equal(rect.edge, edge);
            assert.ok(!rect.blocked);
            inside(rect, bounds);
            clears(rect, [drawer]);
            const along = vertical ? rect.y : rect.x;
            const before = (vertical ? drawer.y : drawer.x) - 186 - 24;
            const after = (vertical ? drawer.y + drawer.height : drawer.x + drawer.width) + 24;
            assert.equal(Math.abs(along - (coord - 93)),
                Math.min(Math.abs(before - (coord - 93)), Math.abs(after - (coord - 93))));
        }
    }
});

test('OSD tries the opposite edge when a target drawer fills its original edge', () => {
    const opposite = { left: 'right', right: 'left', top: 'bottom', bottom: 'top' };
    for (const edge of edges) {
        const inset = layout.insets(edge, 52, 'full', true, 6, 'auto');
        const vertical = edge === 'left' || edge === 'right';
        const target = layout.edgeRect(edge, -1, vertical ? 320 : 1280,
            vertical ? 720 : 320, 1280, 720, inset);
        const actual = { ...target, width: vertical ? 12 : target.width, height: vertical ? target.height : 12 };
        const rect = layout.avoidEdge(edge, 360, 186, 52, 1280, 720, inset, [actual, target], 24);
        assert.equal(rect.edge, opposite[edge]);
        assert.ok(!rect.blocked);
        clears(rect, [actual, target]);
    }
});

test('OSD rotates onto a free perpendicular edge when both parallel edges are occupied', () => {
    for (const edge of edges) {
        const inset = layout.insets(edge, 52, 'full', true, 6, 'auto');
        const vertical = edge === 'left' || edge === 'right';
        const obstacles = (vertical ? ['left', 'right'] : ['top', 'bottom']).map(side =>
            layout.edgeRect(side, -1, vertical ? 140 : 1280, vertical ? 720 : 140, 1280, 720, inset));
        const rect = layout.avoidEdge(edge, 360, 186, 52, 1280, 720, inset, obstacles, 24);
        assert.equal(rect.edge, vertical ? 'top' : 'left');
        assert.equal(rect.width, vertical ? 186 : 52);
        assert.equal(rect.height, vertical ? 52 : 186);
        clears(rect, obstacles);
    }
});

test('OSD clears current and target rectangles throughout fractional drawer animation', () => {
    for (const edge of edges) {
        const inset = layout.insets(edge, 52, 'full', true, 6, 'auto');
        const vertical = edge === 'left' || edge === 'right';
        const target = layout.edgeRect(edge, vertical ? 440 : 720,
            vertical ? 350 : 400, vertical ? 240 : 300, 1280, 720, inset);
        for (let frame = 0; frame <= 30; ++frame) {
            const actual = layout.edgeRect(edge, vertical ? 160 : 320,
                vertical ? 350 * frame / 30 : 220.4,
                vertical ? 160.6 : 300 * frame / 30, 1280, 720, inset);
            const occupied = layout.pixelObstacles([target, actual]);
            const rect = layout.avoidEdge(edge, vertical ? 440.3 : 720.6, 186, 52,
                1280, 720, inset, occupied, 24);
            assert.ok(!rect.blocked);
            clears(rect, occupied);
            assert.equal(rect.x, Math.round(rect.x));
            assert.equal(rect.y, Math.round(rect.y));
        }
    }
});

test('OSD clamps to work insets, shrinks on tiny screens, and stays visible when every edge is full', () => {
    const inset = { left: 60, top: 40, right: 8, bottom: 48 };
    const bounds = { x: 60, y: 40, width: 572, height: 272 };
    for (const edge of edges) {
        for (const coord of [-1, 0, 10000]) {
            const rect = layout.avoidEdge(edge, coord, 186, 52, 640, 360, inset, [], 24);
            assert.equal(rect.edge, edge);
            inside(rect, bounds);
        }
        const tiny = layout.avoidEdge(edge, -1, 186, 52, 170, 160, inset, [], 24);
        inside(tiny, { x: 60, y: 40, width: 102, height: 72 });
        const occupied = layout.avoidEdge(edge, -1, 186, 52, 640, 360, inset, [bounds], 24);
        assert.equal(occupied.blocked, true);
        assert.ok(occupied.width > 0 && occupied.height > 0);
        inside(occupied, bounds);
    }
});

test('volume, mic and brightness OSD events remain visible while Controls is open', () => {
    const source = fs.readFileSync(path.join(__dirname, '../ui/qml/modules/OsdWindow.qml'), 'utf8');
    let positions = 0;
    let restarts = 0;
    const osd = vm.createContext({ controlsOpen: true, shown: false,
        syncPosition() { ++positions; }, autoHideTimer: { restart() { ++restarts; } } });
    vm.runInContext(source.match(/function showOsd\([^)]*\) {[\s\S]*?\n {4}}/)[0], osd);
    for (const kind of ['volume', 'mic', 'brightness']) {
        osd.showOsd(kind, 73, true, 'Muted');
        assert.equal(osd.shown, true);
        assert.equal(osd.osdKind, kind);
        assert.equal(osd.osdValue, 73);
        assert.equal(osd.osdMuted, true);
        assert.equal(osd.osdLabel, 'Muted');
    }
    assert.equal(positions, 1);
    assert.equal(restarts, 3);
    assert.doesNotMatch(source, /onControlsOpenChanged/);
});
test('all bar edges and popup positions stay inside the usable screen', () => {
    for (const edge of edges) {
        for (const style of ['full', 'top_left', 'bar_drawer_no_frame', 'left_only']) {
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

test('auto drawer edge sits opposite the bar on every side', () => {
    assert.equal(layout.drawerEdge('left', 'auto'), 'right');
    assert.equal(layout.drawerEdge('right', 'auto'), 'left');
    assert.equal(layout.drawerEdge('top', 'auto'), 'bottom');
    assert.equal(layout.drawerEdge('bottom', 'auto'), 'top');
    assert.equal(layout.drawerEdge('left', 'left'), 'right');
});

test('Bar + Drawer (no frame) keeps the bar inset with no frame edges', () => {
    for (const edge of edges) {
        const ins = layout.insets(edge, 52, 'bar_drawer_no_frame', true, 6, 'auto');
        for (const side of edges) {
            assert.equal(ins[side], side === edge ? 52 : 0, `${edge}/${side}`);
        }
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

test('lyricsOffset shifts inward along the active edge or corner axes', () => {
    const cases = [
        ['top_center', 40, 60, { dx: 0, dy: 60 }],
        ['bottom_center', 40, 60, { dx: 0, dy: -60 }],
        ['center_left', 40, 60, { dx: 40, dy: 0 }],
        ['center_right', 40, 60, { dx: -40, dy: 0 }],
        ['top_left', 40, 60, { dx: 40, dy: 60 }],
        ['top_right', 40, 60, { dx: -40, dy: 60 }],
        ['bottom_left', 40, 60, { dx: 40, dy: -60 }],
        ['bottom_right', 40, 60, { dx: -40, dy: -60 }],
    ];
    for (const [pos, ox, oy, expected] of cases) {
        assert.deepEqual({ ...layout.lyricsOffset(pos, ox, oy) }, expected, pos);
    }
});

test('edge-panel contact matches the frame tolerance without extending neighbor contact', () => {
    const bounds = { left: 52, top: 8, right: 1272, bottom: 712 };
    const rect = { x: 52, y: 14, width: 340, height: 180 };
    assert.equal(layout.cornerRadii(rect, bounds, 20, [], 8).topRight, 0);
    assert.equal(layout.cornerRadii(rect, bounds, 20).topRight, 20);
    const detachedNeighbor = { x: rect.x + rect.width + 6, y: rect.y, width: 100, height: 180 };
    const radii = layout.cornerRadii(rect, bounds, 20, [detachedNeighbor], 8);
    assert.equal(radii.bottomRight, 20);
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

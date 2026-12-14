const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const read = name => fs.readFileSync(path.join(__dirname, '../ui/qml', name + '.qml'), 'utf8');
const picker = read('components/DesktopStylePicker');
const renderer = read('modules/DesktopWidgetWindow');
const choices = Function('target', 'return ' + picker.match(/choices: ([\s\S]*?\[target\])/)[1]);
const click = Function('Core', 'picker', 'modelData', picker.match(/onClicked: \{([^}]+)\}/)[1]);
const targets = ['clock', 'surface', 'media', 'system'];

for (const view of ['WidgetsManagerView', 'SettingsView']) {
    const source = read('components/' + view);
    assert.deepEqual([...source.matchAll(/DesktopStylePicker\s*\{\s*target: "(\w+)"/g)].map(m => m[1]), targets);
}
for (const target of targets) {
    const ids = target === 'surface' ? ['glass', 'solid_m3'] :
        [...renderer.matchAll(new RegExp(`visible: .*widgetWin\\.${target}Style === "(\\w+)"`, 'g'))].map(m => m[1]);
    assert.deepEqual(choices(target).map(item => item.id).sort(), ids.sort());
    for (const item of choices(target)) {
        const calls = [];
        click({ setClockStyle: id => calls.push(['clock', id]), setWidgetStyle: (...args) => calls.push(args) }, { target }, item);
        assert.deepEqual(calls, [[target, item.id]]);
    }
}

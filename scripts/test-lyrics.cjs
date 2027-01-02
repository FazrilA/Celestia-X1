const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const vm = require('node:vm');
const { test } = require('node:test');

const source = fs.readFileSync(path.join(__dirname, '../ui/qml/modules/TopLyricsWindow.qml'), 'utf8');
function context() {
    const scope = vm.createContext({ Core: { lyricsLineEndMs: 9000, mediaPlaying: true } });
    for (const name of ['karaokeState', 'recomputeSmoothProgress', 'updateDisplayedLyrics']) {
        const fn = source.match(new RegExp(`    function ${name}\\([^]*?\\n    \\}`, 'm'));
        assert.ok(fn, `${name} must remain testable from the actual QML source`);
        vm.runInContext(fn[0], scope);
    }
    return scope;
}

test('whole Unicode words map to native UTF-16 selection ranges without splitting clusters', () => {
    const scope = context();
    const first = 'e\u0301 <3';
    const second = '\u{1f469}\u200d\u{1f680} \u304b\u3099 \u266a';
    const line = { text: `${first}  ${second}`, time_ms: 1000, words: [
        { text: first, start_ms: 1100, end_ms: 1500 },
        { text: second, start_ms: 5000, end_ms: 7000 },
    ] };
    assert.equal(scope.karaokeState(line, 1099).glow, 0);
    const lit = scope.karaokeState(line, 5500);
    assert.equal(lit.completed, first.length);
    assert.equal(line.text.slice(lit.leadStart, lit.leadEnd), second);
    assert.equal(lit.leadEnd, line.text.length);
    assert.equal(lit.glow, 1);
});

test('explicit source ranges select a repeated suffix rather than its untimed prefix', () => {
    const scope = context();
    for (const [prefix, word] of [['la ', 'la'], ['\u{1f469}\u200d\u{1f680} & e\u0301 la ', 'e\u0301 la']]) {
        const line = { text: prefix + word, time_ms: 1000, end_ms: 9000, words: [{
            text: word, start_ms: 5000, end_ms: 6000,
            start_utf16: prefix.length, end_utf16: prefix.length + word.length,
        }] };
        assert.equal(scope.karaokeState(line, 4999).glow, 0);
        const lit = scope.karaokeState(line, 5500);
        assert.equal(lit.leadStart, prefix.length);
        assert.equal(lit.leadEnd, line.text.length);
        assert.equal(line.text.slice(lit.leadStart, lit.leadEnd), word);
    }
});

test('invalid explicit ranges never fall back to searching a different matching word', () => {
    const scope = context();
    for (const range of [
        { start_utf16: 3, end_utf16: 6 },
        { start_utf16: 0, end_utf16: 5 },
        { start_utf16: -1, end_utf16: 1 },
        { start_utf16: 3 },
    ]) {
        const line = { text: 'la la', time_ms: 1000, words: [{
            text: 'la', start_ms: 5000, end_ms: 6000, ...range,
        }] };
        const state = scope.karaokeState(line, 5500);
        assert.equal(state.completed, 0);
        assert.equal(state.glow, 0);
    }
});

test('TTML begin-only cues do not light at paragraph start', () => {
    const scope = context();
    for (const end_ms of [5000, 9000]) {
        const line = { text: 'late', time_ms: 1000, end_ms: 9000, words: [{
            text: 'late', start_ms: 5000, end_ms, start_utf16: 0, end_utf16: 4,
        }] };
        assert.equal(scope.karaokeState(line, 1000).glow, 0);
        assert.equal(scope.karaokeState(line, 4999).completed, 0);
        const lit = scope.karaokeState(line, 5100);
        assert.equal(lit.leadEnd, 4);
        assert.ok(lit.glow > 0);
    }
});

test('gaps do not advance into upcoming words and backwards seeks reset selections', () => {
    const scope = context();
    const line = { text: 'same same', time_ms: 1000, words: [
        { text: 'same', start_ms: 1000, end_ms: 1500 },
        { text: 'same', start_ms: 5000, end_ms: 8000 },
    ] };
    const gap = scope.karaokeState(line, 4000);
    assert.equal(gap.completed, 4);
    assert.equal(gap.glow, 0);
    assert.equal(scope.karaokeState(line, 6000).leadStart, 5);
    const sought = scope.karaokeState(line, 1200);
    assert.equal(sought.completed, 0);
    assert.equal(sought.leadStart, 0);
    assert.equal(sought.leadEnd, 4);
    assert.equal(scope.karaokeState(line, 500).glow, 0);
});

test('line-only sources light as lines, not invented evenly spaced words', () => {
    const scope = context();
    const line = { text: '<b> A & B \u{1f3b5}', time_ms: 2000, end_ms: 6000 };
    assert.equal(scope.karaokeState(line, 1999).completed, 0);
    const lit = scope.karaokeState(line, 2500);
    assert.equal(lit.timed, false);
    assert.equal(lit.completed, line.text.length);
    assert.equal(lit.leadEnd, line.text.length);
    assert.equal(scope.karaokeState(line, 6000).glow, 0);
});

test('a final start-only cue lights at its timestamp without synthesizing a word duration', () => {
    const scope = context();
    const line = { text: 'last', time_ms: 1000,
        words: [{ text: 'last', start_ms: 2500, end_ms: 2500 }] };
    assert.equal(scope.karaokeState(line, 2499).completed, 0);
    const cue = scope.karaokeState(line, 2500);
    assert.equal(cue.timed, true);
    assert.equal(cue.completed, 4);
    assert.equal(cue.glow, 1);
});

test('interpolation is bounded, offset applied once, pause and seek replace the anchor', () => {
    const scope = context();
    Object.assign(scope, { syncMediaPosMs: 1000, syncClockMs: 100, karaokeOffsetMs: 250, now: 200 });
    scope.Date = { now: () => scope.now };
    scope.recomputeSmoothProgress();
    assert.equal(scope.playbackPositionMs, 1350);
    scope.now = 2000;
    scope.recomputeSmoothProgress();
    assert.equal(scope.playbackPositionMs, 1700);
    scope.Core.mediaPlaying = false;
    scope.recomputeSmoothProgress();
    assert.equal(scope.playbackPositionMs, 1250);
    Object.assign(scope, { syncMediaPosMs: 9000, syncClockMs: 2000, now: 2000 });
    scope.recomputeSmoothProgress();
    assert.equal(scope.playbackPositionMs, 9250);
});

test('valid blank gaps stay blank at all three display entry points instead of showing a status note', () => {
    const scope = context();
    const entries = [...source.matchAll(/(?:const incoming|displayedLine) = ([^\n]*Core\.[^\n]*)/g)];
    assert.equal(entries.length, 3);
    for (const [, expression] of entries) {
        Object.assign(scope.Core, { lyricsHasLyrics: true, lyricsCurrentLine: '', lyricsStatusNote: 'Manual file warning' });
        assert.equal(vm.runInContext(expression, scope), '');
        scope.Core.lyricsCurrentLine = 'next';
        assert.equal(vm.runInContext(expression, scope), 'next');
        scope.Core.lyricsHasLyrics = false;
        scope.Core.lyricsCurrentLine = '';
        assert.equal(vm.runInContext(expression, scope), 'Manual file warning');
    }
});

test('blank lyric gaps retain visibility while respecting playback, settings and fullscreen', () => {
    const scope = context();
    const expression = source.match(/readonly property bool shouldShow: ([^]*?)\n\s*readonly property string barEdge/);
    assert.ok(expression);
    Object.assign(scope, { visibleBySetting: true, panelPresented: false, blockedByFullscreen: false });
    Object.assign(scope.Core, { lyricsHasLyrics: true, lyricsCurrentLine: '', lyricsStatusNote: '' });
    const visible = () => !!vm.runInContext(expression[1], scope);
    assert.equal(visible(), true);
    scope.Core.mediaPlaying = false;
    assert.equal(visible(), false);
    scope.panelPresented = true;
    assert.equal(visible(), true);
    scope.panelPresented = false;
    assert.equal(visible(), false);
    scope.panelPresented = true;
    scope.blockedByFullscreen = true;
    assert.equal(visible(), false);
    scope.blockedByFullscreen = false;
    scope.visibleBySetting = false;
    assert.equal(visible(), false);
    scope.visibleBySetting = true;
    scope.Core.lyricsHasLyrics = false;
    assert.equal(visible(), false);
    scope.Core.lyricsStatusNote = 'No valid timestamps';
    assert.equal(visible(), true);
});

test('expanded lyrics follow a selectable empty gap row and backwards seeks', () => {
    const scope = context();
    let transitions = 0;
    Object.assign(scope, {
        visible: true, expanded: true, displayedLine: 'first', outgoingLine: '',
        panelContent: { item: { list: { count: 3, currentIndex: 0 } } },
        Qt: { callLater() {} }, positionPanelLine() {},
        lineTransAnim: { restart: () => transitions++ },
    });
    Object.assign(scope.Core, { lyricsHasLyrics: true, lyricsStatusNote: 'Warning' });
    for (const [index, text] of [[1, ''], [2, 'next'], [1, ''], [0, 'first']]) {
        Object.assign(scope.Core, { lyricsActiveIndex: index, lyricsCurrentLine: text });
        scope.updateDisplayedLyrics();
        assert.equal(scope.displayedLine, text);
        assert.equal(scope.panelContent.item.list.currentIndex, index);
    }
    assert.equal(transitions, 4);
    assert.match(source, /height: Math\.max\(28, baseLyricTxt\.implicitHeight/);
});

test('lyric glyph layers use plain text and a glyph-only shadow instead of HTML/character tokens', () => {
    assert.equal((source.match(/textFormat: TextEdit\.PlainText/g) || []).length, 2);
    assert.match(source, /shadowColor: lyricText\.accent/);
    assert.match(source, /selectionColor: "transparent"/);
    assert.doesNotMatch(source, /Text\.RichText|rgbaCss|tokens\.length|isCjkCode/);
});

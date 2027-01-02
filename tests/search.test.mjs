import assert from 'node:assert/strict';
import test from 'node:test';
import { findEntries, searchEntries } from '../runtime/search.js';

const project = (name, text = '', stack = []) => ({ kind: 'project', name, label: name, text, display_stack: stack });
const action = { kind: 'action', name: 'Pause motion', run() {} };

test('a match in the name comes before one in the text', () => {
    const entries = [project('Other', 'Works with Graph'), project('Graph')];

    const names = findEntries(entries, [], 'graph').map(entry => entry.name);

    assert.deepEqual(names, ['Graph', 'Other']);
});

test('every word has to match, also across name and stack', () => {
    const entries = [project('Kit', 'Tables', ['Rust']), project('Kit two', 'Tables', ['Go'])];

    const names = findEntries(entries, [action], '  kit RUST ').map(entry => entry.name);

    assert.deepEqual(names, ['Kit']);
});

test('without text the first projects and all actions are offered', () => {
    const entries = [{ kind: 'technology', name: 'Rust' },
        ...Array.from({ length: 9 }, (_, index) => project(`P${index}`))];

    const hits = findEntries(entries, [action], ' ');

    assert.deepEqual(hits.map(entry => entry.name), ['P0', 'P1', 'P2', 'P3', 'P4', 'P5', 'Pause motion']);
});

test('actions are found by name and results stay bounded', () => {
    const entries = Array.from({ length: 60 }, (_, index) => project(`Motion ${index}`));

    assert.equal(findEntries([], [action], 'pause')[0], action);
    assert.equal(findEntries(entries, [action], 'motion').length, 40);
});

test('members that the field does not draw can still be found', () => {
    const member = { kind: 'package', name: 'Hidden', label: '@kit/hidden' };
    const owner = { ...project('Kit'), members: [member], satellites: [] };

    const repository = { kind: 'repository', name: 'lint', label: 'lint', text: 'Checks files' };

    const entries = searchEntries({ owners: [owner], families: [], repositories: [repository], technologies: [],
        domains: [], interests: [] });

    assert.equal(findEntries(entries, [], '@kit/hid')[0], member);
    assert.equal(findEntries(entries, [], 'checks files')[0], repository);
});

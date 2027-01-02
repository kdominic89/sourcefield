import assert from 'node:assert/strict';
import test from 'node:test';
import { buildModel } from '../runtime/model.js';
import { describeStep, replaySteps } from '../runtime/replay.js';
import { arrivalPoint, cutCurve } from '../runtime/scene.js';

/** A profile whose projects publish packages, with one technology per listed project. */
function profile(projects, uses = []) {
    const nodes = [{ id: 'domain:me', kind: 'domain', domain: 'me', label: 'Me' }];
    const edges = [];

    for (const [id, packages] of Object.entries(projects)) {
        nodes.push({ id: `project:${id}`, kind: 'project', domain: 'me', label: id.toUpperCase() },
            { id: `publication:${id}`, kind: 'publication', domain: 'me', label: id.toUpperCase() });

        for (const name of packages) {
            nodes.push({ id: `package:${name}`, kind: 'package', domain: 'me', label: name });
            edges.push({ from: `publication:${id}`, to: `package:${name}`, kind: 'publishes' });
        }
    }

    for (const id of uses) {
        nodes.push({ id: `technology:${id}`, kind: 'technology', label: id, tags: ['language'] });
        edges.push({ from: `technology:${id}`, to: `project:${id}`, kind: 'implemented-with' });
    }

    return buildModel({ nodes, edges });
}

const added = (kind, id) =>
    ({ kind: `${kind}-added`, id, ...(kind === 'project' ? { label: id } : { provider: 'nuget' }) });
const version = (id, to, channel = 'latest') =>
    ({ kind: 'version', provider: 'nuget', id, channel, from: '0.1.0', to });
const described = (changes, model, before = model) => {
    const { lines, marks } = describeStep({ changes }, model, before);

    return { lines: lines.map(({ kind, title, text }) => [kind, title, text]), marks: Object.fromEntries(marks) };
};

test('a replay visits the first day, every day with an event and the published state', () => {
    const choices = ['2026-01-01', '2026-01-02', '2026-01-03', '2026-01-04', '2026-01-05'].map(date => ({ date }));
    const changes = [
        { ...added('project', 'a'), date: '2026-01-01' },
        { kind: 'baseline', id: 'p', to: '1.0.0', date: '2026-01-02' },
        { ...version('p', '1.1.0'), date: '2026-01-03' },
        { ...version('p', '1.2.0'), date: '2026-01-05' },
    ];

    const steps = replaySteps(choices, { changes });

    assert.deepEqual(steps.map(step => step.index), [0, 2, 4]);
    assert.deepEqual(steps.map(step => step.changes.length), [1, 1, 1]);
    assert.deepEqual(steps.map(step => [step.first, step.last]), [[true, false], [false, false], [false, true]]);
    assert.deepEqual(replaySteps(choices, null).map(step => step.index), [0, 4]);
});

test('the first day lists its projects', () => {
    const { lines } = describeStep({ first: true, changes: [] }, profile({ a: [], b: [], c: [], d: [] }), null);

    assert.deepEqual(lines, [{ kind: 'added', title: '4 projects', text: 'A, B and 2 more' }]);
});

test('new projects and packages are counted, and a single one is named', () => {
    const model = profile({ a: ['A.One', 'A.Two'], b: ['B.One'] });

    assert.deepEqual(described([added('project', 'b'), added('package', 'b.one')], model).lines,
        [['added', 'New project', 'B'], ['package', 'New package', 'b.one']]);
    assert.deepEqual(described([added('project', 'a'), added('project', 'b'), added('package', 'A.One'),
        added('package', 'A.Two'), added('package', 'B.One')], model).lines,
    [['added', '2 new projects', 'A, B'], ['package', '3 new packages', 'A, B']]);
});

test('versions are grouped by project, and every package keeps its own', () => {
    const model = profile({ a: ['A.One', 'A.Two'], b: ['B.One'] });
    const changes = [version('A.One', '2.0.0'), version('A.One', '2.0.0', '.NET 10'), version('A.Two', '1.9.0'),
        version('b.ONE', '3.0.0'), version('B.One', undefined, 'next')];

    assert.deepEqual(described(changes, model), {
        lines: [['version', 'A', '2.0.0, 1.9.0'], ['version', 'B', '3.0.0']],
        marks: {
            'package:A.One': '2.0.0', 'package:A.Two': '1.9.0', 'package:B.One': '3.0.0',
            'project:a': '2.0.0, 1.9.0', 'project:b': '3.0.0',
        },
    });
});

test('a package belongs to its own registry, also if another one holds the same name', () => {
    const model = profile({ a: ['Kit'] });
    const member = { id: 'package:npm:kit', label: 'kit', provider: 'npm' };
    const owner = { id: 'project:web', name: 'Web', packages: [member] };
    const both = { ...model, owners: [...model.owners, owner] };

    assert.deepEqual(described([{ ...version('kit', '4.0.0'), provider: 'npm' }], both), {
        lines: [['version', 'Web', '4.0.0']], marks: { 'package:npm:kit': '4.0.0', 'project:web': '4.0.0' },
    });
});

test('removed entries and new connections are named, lost connections are not', () => {
    const small = profile({ a: [], b: [] }, ['a']);
    const large = profile({ a: [], b: [], c: ['C.One'] }, ['a', 'b']);
    const removed = [{ kind: 'project-removed', id: 'c' }, { kind: 'package-removed', id: 'C.One' }];

    assert.deepEqual(described(removed, small, large).lines, [['removed', 'Removed', 'C, C.One']]);
    assert.deepEqual(described([], large, small).lines, [['link', '1 new connection', 'to technologies']]);
});

test('a growing connection follows its own curve', () => {
    const curve = { start: [0, 0, 0], first: [1, 2, 0], second: [3, 2, 0], end: [4, 0, 0] };
    const half = cutCurve(curve, .5);

    assert.equal(cutCurve(curve, 1), curve);
    assert.deepEqual(half.start, curve.start);
    assert.deepEqual(half.end, [2, 1.5, 0]);
    assert.deepEqual(cutCurve(curve, 0).end, curve.start);
});

test('an arriving entry comes closer with every step and ends at its place', () => {
    const [goal, hub] = [[3, 1, 2], [1, 0, 1]];
    const distances = [0, .25, .5, .75, 1].map(share =>
        Math.hypot(...arrivalPoint(goal, hub, share).map((value, axis) => value - goal[axis])));

    assert.ok(distances.every((distance, index) => !index || distance < distances[index - 1]), String(distances));
    assert.ok(distances.at(-1) < 1e-9);
    assert.ok(arrivalPoint([0, 0, 0], [0, 0, 0], .5).every(Number.isFinite));
});

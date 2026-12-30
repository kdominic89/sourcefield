import assert from 'node:assert/strict';
import test from 'node:test';
import { dailyHistory, joinedPackages } from '../runtime/history.js';

const counter = values => ({ kind: 'downloads', period: 'lifetime', provider: 'nuget', values });
const dates = count => Array.from({ length: count }, (_, day) =>
    new Date(Date.UTC(2026, 0, day + 1)).toISOString().slice(0, 10));

test('curve markers include only additions from the plotted provider after its baseline', () => {
    const days = dates(4);
    const changes = ['nuget', 'npm', 'nuget', 'nuget'].map((provider, i) =>
        ({ kind: 'package-added', provider, date: days[i], id: String(i) }));

    const markers = joinedPackages({ dates: days, changes }, days[2]);

    assert.deepEqual([...markers], [[days[2], 1]]);
});

test('missing samples, counter resets and first observations do not inflate growth', () => {
    const series = [counter([5, null, 8, 2, 4]), counter([null, 100, 102, null, 110])];

    const { days } = dailyHistory({ dates: dates(5), changes: [], series });

    assert.deepEqual(days.map(day => day.gain), [0, 5, 0, 10]);
});

test('five thousand days require one pass over the observations', () => {
    let reads = 0;
    const values = new Proxy(Array.from({ length: 5000 }, (_, i) => i), {
        get(target, key) {
            if (typeof key === 'string' && /^\d+$/.test(key) && ++reads > target.length) {
                assert.fail('Reread historical counters');
            }

            return target[key];
        },
    });

    const { days } = dailyHistory({ dates: dates(values.length), changes: [], series: [counter(values)] });

    assert.equal(days.length, 4999);
    assert.ok(days.every(day => day.gain === 1));
});

test('a timeline awaiting its first publication has no activity', () => {
    const timeline = { dates: [], series: [], changes: [] };

    const result = dailyHistory(timeline);

    assert.deepEqual(result, { days: [], periods: [] });
});

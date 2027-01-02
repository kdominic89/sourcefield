/*
 * This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
 * If a copy of the MPL was not distributed with this file, You can obtain one at
 * https://mozilla.org/MPL/2.0/.
 */

import { PROVIDER_LABELS } from './providers.js';

/** Parts of a state whose members change on their own, as in the generator. */
const COLLECTIONS = ['nodes', 'edges', 'packages', 'activity', 'sections', 'icons'];

/** Change the named fields of an object and replace everything else. Earlier states keep their own objects. */
function merged(old, change) {
    const plain = value => value !== null && typeof value === 'object' && !Array.isArray(value);
    if (!plain(old) || !plain(change)) return change;

    return Object.fromEntries(Object.entries({ ...old, ...change }).filter(([, value]) => value !== null));
}

/** A state as separate entries, which the lines of the history file change one after another. */
class StateParts {
    constructor() {
        this.fields = new Map();
        this.members = new Map(COLLECTIONS.map(name => [name, new Map()]));
    }

    /** Find the map that holds an entry and its name there. */
    place(key) {
        const end = key.indexOf('/');
        const members = this.members.get(key.slice(0, Math.max(end, 0)));

        return members ? [members, key.slice(end + 1)] : [this.fields, key];
    }

    apply({ set, gone = [], order = {} }) {
        for (const key of gone) {
            const [map, name] = this.place(key);
            if (!map.delete(name)) throw new Error('Invalid history: unknown entry removed');
        }

        for (const [key, change] of Object.entries(set)) {
            const [map, name] = this.place(key);
            map.set(name, merged(map.get(name), change));
        }

        for (const [collection, names] of Object.entries(order)) {
            const members = this.members.get(collection);

            if (new Set(names).size !== members?.size || !names.every(name => members.has(name))) {
                throw new Error('Invalid history: incomplete order');
            }

            this.members.set(collection, new Map(names.map(name => [name, members.get(name)])));
        }
    }

    state(generatedAt) {
        const state = { ...Object.fromEntries(this.fields), generated_at: generatedAt };

        for (const [name, members] of this.members) {
            // States without provider sections or own icons leave these out.
            if (!members.size && ['sections', 'icons'].includes(name)) continue;

            state[name] = name === 'icons' ? Object.fromEntries(members) : [...members.values()];
        }

        return state;
    }
}

/** Join the daily numbers again. A counter without a new number keeps the one from the day before. */
function joinedDays(days) {
    const dates = days.map(([date]) => date);
    const series = new Map();
    const changes = [];
    const since = {};

    for (const [index, [date, day]] of days.entries()) {
        for (const { values } of series.values()) values.push(values.at(-1) ?? null);

        for (const [provider, kinds] of Object.entries(day.counters ?? {})) {
            for (const [kind, periods] of Object.entries(kinds)) {
                for (const [period, packages] of Object.entries(periods)) {
                    for (const [id, value] of Object.entries(packages)) {
                        const key = JSON.stringify([provider, id, kind, period]);

                        if (!series.has(key)) {
                            series.set(key, { provider, id, kind, period, values: Array(index + 1).fill(null) });
                        }

                        series.get(key).values[index] = value;
                    }
                }
            }
        }

        changes.push(...(day.changes ?? []).map(change => ({ ...change, date })));

        for (const [provider, start] of Object.entries(day.since ?? {})) {
            since[provider] = { ...since[provider], [date]: start };
        }
    }

    return { schema_version: 1, dates, since, series: [...series.values()], changes };
}

/** Every published state in time order, restored from the changes when it is needed. */
export class RecordedHistory {
    #lines = [];
    #parts = new StateParts();
    #applied = 0;

    /** @param {string} text Complete history file. */
    constructor(text) {
        const lines = text.split('\n');
        if (lines.pop() !== '') throw new Error('Invalid history: incomplete line');

        const days = [];
        let hash = null;

        this.entries = [];

        for (const [index, line] of lines.map(line => JSON.parse(line)).entries()) {
            if (line.version !== (index === 0 ? 1 : undefined)) throw new Error('Unsupported history version');

            if (!line.set) {
                if (!line.day) throw new Error('Invalid history: neither a state nor a day');

                days.push([line.at, line.day]);
                continue;
            }

            const time = Date.parse(line.at);

            if (!(time > Date.parse(this.entries.at(-1)?.generated_at ?? '0000-01-01'))) {
                throw new Error('Invalid history: states are not in time order');
            }

            hash = line.set.semantic_hash ?? hash;
            this.entries.push({ position: this.#lines.length, hash, generated_at: line.at });
            this.#lines.push(line);
            if (line.day) days.push([new Date(time).toISOString().slice(0, 10), line.day]);
        }

        this.timeline = validatedTimeline(joinedDays(days));
    }

    /** Restore one state. Moving forward continues from the last one. */
    state({ position, generated_at: generatedAt }) {
        if (position < this.#applied - 1) {
            this.#parts = new StateParts();
            this.#applied = 0;
        }

        while (this.#applied <= position) this.#parts.apply(this.#lines[this.#applied++]);

        return this.#parts.state(generatedAt);
    }
}

/** Accept a real ISO calendar day only. */
function isDay(value) {
    const time = typeof value === 'string' ? Date.parse(`${value}T00:00:00Z`) : NaN;

    return Number.isFinite(time) && new Date(time).toISOString().slice(0, 10) === value;
}

/** Apply one daily change. It must match the inventory left by all earlier ones. */
function replayChange(change, projects, packages) {
    const named = value => typeof value === 'string' && value !== '';
    const keys = Object.keys(change).filter(key => !['date', 'kind', 'id'].includes(key)).sort().join();

    if (!named(change.id)) return false;

    if (['project-added', 'project-removed'].includes(change.kind)) {
        const added = change.kind === 'project-added';

        if (keys !== (added ? 'label' : '') || (added && !named(change.label))) return false;
        if (!added) return projects.delete(change.id);

        return !projects.has(change.id) && Boolean(projects.add(change.id));
    }

    const key = JSON.stringify([change.provider, change.id]);
    const channels = packages.get(key);

    if (!Object.hasOwn(PROVIDER_LABELS, change.provider)) return false;
    if (change.kind === 'package-removed') return keys === 'provider' && packages.delete(key);
    if (change.kind === 'package-added') return keys === 'provider' && !channels &&
        Boolean(packages.set(key, new Map()));

    const { channel, from, to } = change;

    if (!['baseline', 'version'].includes(change.kind) || !channels || !named(channel) || from === to ||
        !['channel,from,provider', 'channel,provider,to', 'channel,from,provider,to'].includes(keys) ||
        [from, to].some(value => value !== undefined && !named(value)) ||
        (change.kind === 'baseline' && from !== undefined) || channels.get(channel) !== from) return false;

    if (to === undefined) channels.delete(channel);
    else channels.set(channel, to);

    return true;
}

/** Check daily numbers and changes with the generator's own replay rules. */
export function validatedTimeline(timeline) {
    const { dates, series, changes, since = {} } = timeline ?? {};

    if (timeline?.schema_version !== 1 || ![dates, series, changes].every(Array.isArray) ||
        !dates.every((date, index) => isDay(date) && (index === 0 || dates[index - 1] < date))) {
        throw new Error('Invalid history timeline');
    }

    const positions = new Map(dates.map((date, index) => [date, index]));
    const known = Object.keys(PROVIDER_LABELS);
    const only = (value, ...keys) => Object.keys(value).every(key => keys.includes(key));
    const counters = new Set(series.map(row => JSON.stringify([row?.provider, row?.id, row?.kind, row?.period])));
    const projects = new Set();
    const packages = new Map();
    let last = 0;

    const valid = only(timeline, 'schema_version', 'dates', 'since', 'series', 'changes') &&
        counters.size === series.length && series.every(row => known.includes(row.provider) &&
        only(row, 'provider', 'id', 'kind', 'period', 'values') &&
        [row.id, row.kind, row.period].every(value => typeof value === 'string' && value) &&
        Array.isArray(row.values) && row.values.length === dates.length &&
        row.values.every(value => value === null || (Number.isSafeInteger(value) && value >= 0))) &&
        Object.entries(since).every(([provider, periods]) => known.includes(provider) &&
            Object.keys(periods).length > 0 && Object.entries(periods).every(([end, start]) =>
                positions.has(end) && positions.has(start) && start < end)) &&
        changes.every(change => {
            const position = positions.get(change?.date) ?? -1;
            const ordered = position >= last;

            last = position;

            return ordered && replayChange(change, projects, packages);
        });

    if (!valid) throw new Error('Invalid history timeline');

    return timeline;
}

/** Describe the exact numbers and changes of one recorded day. */
export function dayCaption(timeline, date) {
    const position = timeline.dates.indexOf(date);
    const totals = new Map();

    for (const { provider, kind, period, values } of timeline.series) {
        if (kind !== 'downloads' || period !== 'lifetime' || values[position] === null) continue;

        totals.set(provider, (totals.get(provider) ?? 0) + values[position]);
    }

    const parts = [...totals].map(([provider, total]) =>
        `${PROVIDER_LABELS[provider]} ${total.toLocaleString('en-US')} downloads`);
    // A release appears in the newest version and in its line, so count packages.
    const today = timeline.changes.filter(change => change.date === date && change.kind !== 'baseline');
    const count = kinds => new Set(today.filter(change => kinds.includes(change.kind))
        .map(change => JSON.stringify([change.kind, change.provider, change.id]))).size;

    for (const [name, kinds] of [
        ['updated', ['version']], ['added', ['project-added', 'package-added']],
        ['removed', ['project-removed', 'package-removed']],
    ]) {
        const number = count(kinds);

        if (number) parts.push(`${number} ${name}`);
    }

    return [date, ...parts].join(' / ');
}

/** Offer every recorded day, newest first, with the full state that lies closest to it. */
export function historyChoices(entries, timeline) {
    const states = entries
        .map(entry => ({ entry, day: new Date(entry.generated_at).toISOString().slice(0, 10) }))
        .map(state => ({ ...state, time: Date.parse(state.day) }))
        .sort((left, right) => Date.parse(left.entry.generated_at) - Date.parse(right.entry.generated_at));

    if (!states.length) return [];

    let position = 0;

    // Days and states are both in time order, so the closest state only moves forward.
    return timeline.dates.map(date => {
        const distance = index => Math.abs(states[index].time - Date.parse(date));

        while (position + 1 < states.length && distance(position + 1) <= distance(position)) position += 1;

        const { entry, day } = states[position];
        const caption = () => dayCaption(timeline, date) + (day === date ? '' : ` / field from ${day}`);

        return { value: date, date, day, entry, caption };
    }).reverse();
}

/** Read the counters whose values may be compared from day to day. */
function lifetimeDownloads(timeline, provider) {
    return timeline.series.filter(row =>
        row.provider === provider && row.kind === 'downloads' && row.period === 'lifetime');
}

// A refresh replaces the entire timeline. Reuse its totals across replay frames without keeping old states alive.
const totalsByTimeline = new WeakMap();

/** Sum only observed counters. Unknown days must not introduce a zero into the curve. */
function curvePoints(timeline, rows) {
    const points = [];

    for (const [index, date] of timeline.dates.entries()) {
        let total = null;

        for (const row of rows) {
            const value = row.values[index];
            if (value !== null) total = (total ?? 0) + value;
        }

        if (total !== null) points.push({ date, value: total });
    }

    return points;
}

/**
 * Follow the lifetime downloads of one provider.
 * @param {object} timeline Validated daily history.
 * @param {string} until Last day to include.
 * @param {Set<string>|null} packages Package IDs to add up, or all.
 * @returns {{date: string, value: number}[]} One total per recorded day, from the first known number.
 */
export function downloadCurve(timeline, until, packages = null, provider = 'nuget') {
    let points = packages ? null : totalsByTimeline.get(timeline)?.get(provider);

    if (!points) {
        const rows = lifetimeDownloads(timeline, provider).filter(row => !packages || packages.has(row.id));
        points = curvePoints(timeline, rows);

        if (!packages) {
            const totals = totalsByTimeline.get(timeline) ?? new Map();
            totals.set(provider, points);
            totalsByTimeline.set(timeline, totals);
        }
    }

    let low = 0;
    let high = points.length;

    while (low < high) {
        const middle = Math.floor((low + high) / 2);
        if (points[middle].date <= until) low = middle + 1;
        else high = middle;
    }

    return points.slice(0, low);
}

/** Count the packages that joined on each day after the first. */
export function joinedPackages(timeline, until, provider = 'nuget') {
    const joined = new Map();

    for (const change of timeline.changes) {
        if (change.provider !== provider || change.kind !== 'package-added' ||
            change.date === timeline.dates[0] || change.date > until) continue;

        joined.set(change.date, (joined.get(change.date) ?? 0) + 1);
    }

    return joined;
}

/** Move a calendar day. */
function shiftDay(date, days) {
    return new Date(Date.parse(date) + days * 864e5).toISOString().slice(0, 10);
}

/** Keep the last measurement across gaps. The first observation and downward revisions are not growth. */
function dailyGains(rows, length) {
    const gains = new Float64Array(length);

    for (const { values } of rows) {
        let previous = null;

        for (let index = 0; index < length; index++) {
            const value = values[index];
            if (value === null) continue;

            if (previous !== null) gains[index] += Math.max(0, value - previous);

            previous = value;
        }
    }

    return gains;
}

/** Join the changes of one day into one item per package, with one step per line of versions. */
function dayItems(changes) {
    const items = new Map();

    for (const { kind, provider = null, id, label = null, from, to } of changes) {
        const project = kind.startsWith('project');
        const key = JSON.stringify([project, provider, id]);
        if (!items.has(key)) items.set(key, { project, provider, id, label, added: false, removed: false, steps: [] });

        const item = items.get(key);
        if (kind.endsWith('added')) Object.assign(item, { added: true, removed: false });
        else if (kind.endsWith('removed')) Object.assign(item, { removed: true, added: false });
        else if (from !== undefined && !item.steps.some(step => step.from === from && step.to === to)) {
            item.steps.push({ from, to: to ?? null });
        }
    }

    // A new package lists its first versions too, which are no updates.
    return [...items.values()].map(item => item.added ? { ...item, steps: [] } : item)
        .filter(item => item.added || item.removed || item.steps.length);
}

/**
 * Describe every calendar day after the first one.
 * @param {object} timeline Validated daily history.
 * @returns {{days: object[], periods: object[]}} Days with growth and changes. Where a counter stood still
 * and then jumped, its days share one period, because nobody knows the day of each download.
 */
export function dailyHistory(timeline, provider = 'nuget') {
    const { dates, changes } = timeline;
    if (dates.length < 2) return { days: [], periods: [] };

    const gains = dailyGains(lifetimeDownloads(timeline, provider), dates.length);
    const positions = new Map();
    const starts = timeline.since?.[provider] ?? {};
    const byDay = Map.groupBy(changes.filter(change => change.kind !== 'baseline'), change => change.date);
    const days = [];
    const periods = [];

    let recorded = 1;

    for (let date = shiftDay(dates[0], 1); date <= dates.at(-1); date = shiftDay(date, 1)) {
        positions.set(date, days.length);

        days.push({
            date, gain: date === dates[recorded] ? gains[recorded++] : 0,
            items: dayItems(byDay.get(date) ?? []), period: null,
        });
    }

    for (const [end, start] of Object.entries(starts)) {
        const covered = days.slice((positions.get(start) ?? -1) + 1, positions.get(end) + 1);
        if (covered.length < 2) continue;

        const gain = covered.reduce((sum, day) => sum + day.gain, 0);
        const period = { from: covered[0].date, to: end, days: covered.length, gain };
        periods.push(period);
        for (const day of covered) day.period = period;
    }

    return { days, periods };
}

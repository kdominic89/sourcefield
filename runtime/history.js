/*
 * This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
 * If a copy of the MPL was not distributed with this file, You can obtain one at
 * https://mozilla.org/MPL/2.0/.
 */

import { PROVIDER_LABELS } from './providers.js';

/** Same bound as the generator and the artifact validator. */
export const MAX_HISTORY_ENTRIES = 1024;

/** Validate the complete producer protocol before publishing any selectable history entries. */
export function validatedHistoryEntries(index) {
    if (![3, 4].includes(index?.schema_version) || !Array.isArray(index.states) ||
        index.states.length > MAX_HISTORY_ENTRIES ||
        (index.timeline !== undefined && index.timeline !== 'timeline.json')) {
        throw new Error('Unsupported history format or capacity; run the explicit migration tool');
    }

    const identities = new Set();

    for (const entry of index.states) {
        if (typeof entry?.hash !== 'string' || !/^[a-f0-9]{16,64}$/i.test(entry.hash)) {
            throw new Error('Invalid history hash');
        }

        if (index.schema_version === 4 ? ![3, 4].includes(entry.state_schema) : entry.state_schema !== undefined) {
            throw new Error('Invalid history entry schema');
        }

        // Native semantic identifiers are uppercase; archive filenames are canonical lowercase.
        const identity = entry.hash.toLowerCase();

        if (entry.file !== `${identity}.json` || identities.has(identity)) {
            throw new Error('Invalid history filename or duplicate identity');
        }

        identities.add(identity);
    }

    return index.states;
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
    if (!timeline) {
        return entries.map(entry => {
            const hash = entry.hash.toLowerCase();

            const day = entry.generated_at?.slice(0, 10) ?? null;

            return { value: hash, date: day, day, entry, caption: () => `${day ?? 'State'} / ${hash.slice(0, 8)}` };
        });
    }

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

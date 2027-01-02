const COLLECTIONS = ['nodes', 'edges', 'packages', 'activity', 'sections'];

/** Write each state in full, so that a test can also publish one that the generator would refuse. */
function stateLines(states) {
    let known = [];

    return states.map(({ generated_at: at, icons = {}, ...state }) => {
        const fields = Object.entries(state).filter(([name]) => !COLLECTIONS.includes(name));
        const members = COLLECTIONS.flatMap(name =>
            (state[name] ?? []).map((value, index) => [`${name}/${index}`, value]));
        const entries = [...fields, ...members, ...Object.entries(icons).map(([id, icon]) => [`icons/${id}`, icon])];
        const gone = known;
        known = entries.map(([key]) => key);

        return { at, set: Object.fromEntries(entries), gone };
    });
}

/** Split daily numbers into the record of each day. */
function dayRecords({ dates, series = [], changes = [], since = {} }) {
    return new Map(dates.map((day, index) => {
        const counters = {};

        for (const { provider, kind, period, id, values } of series) {
            ((((counters[provider] ??= {})[kind] ??= {})[period] ??= {}))[id] = values[index];
        }

        const starts = Object.entries(since).filter(([, periods]) => day in periods);

        return [day, {
            counters, since: Object.fromEntries(starts.map(([provider, periods]) => [provider, periods[day]])),
            changes: changes.filter(change => change.date === day).map(({ date, ...change }) => change),
        }];
    }));
}

/**
 * Write a history file.
 * @param {object[]} states Complete states in time order.
 * @param {object} timeline Daily numbers, or nothing for days without any.
 */
export function historyText(states, timeline = null) {
    const lines = stateLines(states);
    const days = timeline ? dayRecords(timeline) :
        new Map(lines.map(({ at }) => [new Date(at).toISOString().slice(0, 10), {}]));

    for (const [day, record] of days) {
        const line = lines.findLast(({ at }) => new Date(at).toISOString().startsWith(day));
        if (line) line.day = record;
        else lines.push({ at: day, day: record });
    }

    lines.sort((left, right) => Date.parse(left.at) - Date.parse(right.at));
    if (lines.length) lines[0] = { version: 1, ...lines[0] };

    return lines.map(line => `${JSON.stringify(line)}\n`).join('');
}

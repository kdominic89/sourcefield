/*
 * This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
 * If a copy of the MPL was not distributed with this file, You can obtain one at
 * https://mozilla.org/MPL/2.0/.
 */

import { formatDate, h, number, plural } from './dom.js';
import { downloadCurve } from './history.js';

const MAX_NAMES = 3;
const KINDS = ['project-added', 'package-added', 'version', 'project-removed', 'package-removed'];

/** Days on which something happened, as positions of the slider. The published state always ends them. */
export function replaySteps(choices, timeline) {
    const days = new Map();

    for (const change of timeline?.changes ?? []) {
        if (!KINDS.includes(change.kind)) continue;
        if (!days.has(change.date)) days.set(change.date, []);
        days.get(change.date).push(change);
    }

    return choices.flatMap((choice, index) => {
        const changes = days.get(choice.date) ?? [];
        const last = index === choices.length - 1;

        return index === 0 || last || changes.length ? [{ index, changes, first: index === 0, last }] : [];
    });
}

/** Two registries can hold the same name, and NuGet does not distinguish its case. */
const packageKey = (provider, id) => `${provider}:${id.toLowerCase()}`;

/** Find the packages that changes name. */
function packagesOf(model) {
    return new Map(model.owners.flatMap(owner =>
        owner.packages.map(member => [packageKey(member.provider, member.label), { member, owner }])));
}

const listed = names => names.length <= MAX_NAMES ? names.join(', ') :
    `${names.slice(0, MAX_NAMES - 1).join(', ')} and ${names.length - MAX_NAMES + 1} more`;

/** Say what happened on a day: one line per kind, and one per project and version. */
export function describeStep(step, model, before) {
    const packages = packagesOf(model);
    const older = before ? packagesOf(before) : new Map();
    const of = kind => step.changes.filter(change => change.kind === kind);
    const find = ({ provider, id }) => {
        const key = packageKey(provider, id);

        return packages.get(key) ?? older.get(key);
    };
    const lines = [];
    const marks = new Map();

    if (step.first) {
        const projects = model.owners.filter(owner => owner.kind === 'project');
        lines.push({
            kind: 'added', title: plural(projects.length, 'project'), text: listed(projects.map(item => item.name)),
        });

        return { lines, marks };
    }

    const fresh = of('project-added').map(change => model.byId.get(`project:${change.id}`)?.name ?? change.label);

    if (fresh.length) {
        lines.push({
            kind: 'added', title: fresh.length > 1 ? `${fresh.length} new projects` : 'New project',
            text: listed(fresh),
        });
    }

    const added = of('package-added');

    if (added.length) {
        const names = [...new Set(added.map(change => find(change)?.owner.name).filter(Boolean))];
        lines.push({
            kind: 'package', title: added.length > 1 ? `${added.length} new packages` : 'New package',
            text: added.length > 1 && names.length ? listed(names) : added[0].id,
        });
    }

    const releases = new Map();

    for (const change of of('version').filter(({ to }) => to)) {
        const { owner, member } = find(change) ?? {};
        const key = owner?.id ?? change.id;
        const release = releases.get(key) ?? { name: owner?.name ?? change.id, versions: new Set() };
        release.versions.add(change.to);
        releases.set(key, release);
        if (member) marks.set(member.id, change.to);
    }

    for (const [id, { name, versions }] of releases) {
        const text = listed([...versions]);
        marks.set(id, text);
        lines.push({ kind: 'version', title: name, text });
    }

    const gone = [...of('project-removed').map(({ id }) => before?.byId.get(`project:${id}`)?.name ?? id),
        ...of('package-removed').map(change => change.id)];
    if (gone.length) lines.push({ kind: 'removed', title: 'Removed', text: listed(gone) });

    if (before) {
        const links = state => state.technologies.reduce((sum, item) => sum + item.links.length, 0);
        const more = links(model) - links(before);
        if (more > 0) lines.push({ kind: 'link', title: plural(more, 'new connection'), text: 'to technologies' });
    }

    return { lines, marks };
}

/** The day, what happened on it and the downloads that run along. */
export class ReplayCard {
    constructor(root) {
        this.root = root;
        this.points = [];
        this.day = h('b', { class: 'replay-day' });
        this.downloads = h('span', { class: 'replay-downloads' });
        this.list = h('ul', {});
        root.append(h('p', {}, this.day, ' ', this.downloads), this.list);
        root.hidden = true;
    }

    setTimeline(timeline) {
        this.points = timeline.dates.length ? downloadCurve(timeline, timeline.dates.at(-1)) : [];
    }

    setDay(date, latest = false) {
        const total = this.points.findLast(point => point.date <= date)?.value;
        this.day.textContent = latest ? 'Latest' : formatDate(date);
        this.downloads.textContent = total ? `${number(total)} downloads` : '';
    }

    setLines(lines) {
        this.list.replaceChildren(...lines.map(({ kind, title, text }, index) =>
            h('li', { class: `replay-${kind}`, vars: { '--order': index } },
                h('i', { 'aria-hidden': 'true' }), h('b', {}, title), ' ', h('span', {}, text))));
    }
}
